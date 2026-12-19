use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, OpenOptions},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use crate::sqlite_cache::{ConnectionCache, Lease};

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use serde_json::{Map, Value, json};

use super::{
    activity::{self, ActivityPage},
    Parent, context_rows, history::{self, Checkpoint}, normalize_conversation, valid_task_id, worker::Context,
};

const DATABASE: &str = "sub_agents.sqlite3";

// Execution holds this through each read-modify-write of the child registry.
// Migration stages its files before taking the same lock for publication.
static MUTATION: Mutex<()> = Mutex::new(());

pub(super) fn mutation_guard() -> io::Result<MutexGuard<'static, ()>> {
    MUTATION
        .lock()
        .map_err(|_| io::Error::other("Child registry is unavailable"))
}

// A restore runs under the main Store lock. It must never wait for a child
// registry writer that may itself be waiting to enter the main runtime.
pub(super) fn try_mutation_guard() -> io::Result<MutexGuard<'static, ()>> {
    MUTATION.try_lock().map_err(|_| io::Error::other("Child registry is busy; retry the restore"))
}

pub(super) type Record = Map<String, Value>;
pub(super) type Records = BTreeMap<String, Record>;
type ByConversation = HashMap<String, Records>;

#[derive(PartialEq, Eq)]
pub(super) struct DatabaseId {
    path: PathBuf,
    #[cfg(unix)]
    inode: (u64, u64),
    #[cfg(windows)]
    created: u64,
}

impl DatabaseId {
    fn new(path: &Path, metadata: &fs::Metadata) -> Self {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        Self {
            path: path.to_owned(),
            #[cfg(unix)]
            inode: (metadata.dev(), metadata.ino()),
            #[cfg(windows)]
            created: metadata.creation_time(),
        }
    }
}

pub(super) struct Registry {
    data_dir: PathBuf,
    readers: Arc<ConnectionCache<DatabaseId>>,
    writers: Arc<ConnectionCache<DatabaseId>>,
}

impl Registry {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir, readers: Arc::default(), writers: Arc::default() }
    }

    pub(super) fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub(super) fn connect(&self, write: bool) -> io::Result<Option<Lease<DatabaseId>>> {
        let root = match self.data_dir.canonicalize() {
            Ok(root) => root,
            Err(error) if error.kind() == ErrorKind::NotFound && !write => return Ok(None),
            Err(error) => return Err(error),
        };
        let path = root.join(DATABASE);
        if write {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(_) => (),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error),
            }
        }
        let identity = match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => DatabaseId::new(&path, &metadata),
            Ok(_) => return Err(ErrorKind::PermissionDenied.into()),
            Err(error) if error.kind() == ErrorKind::NotFound && !write => return Ok(None),
            Err(error) => return Err(error),
        };
        let (cache, access) = if write {
            (&self.writers, OpenFlags::SQLITE_OPEN_READ_WRITE)
        } else {
            (&self.readers, OpenFlags::SQLITE_OPEN_READ_ONLY)
        };
        let mut db = cache.checkout(identity, || -> io::Result<Connection> {
            let db = Connection::open_with_flags(path, access | OpenFlags::SQLITE_OPEN_NOFOLLOW)
                .map_err(sql)?;
            db.busy_timeout(Duration::from_secs(15)).map_err(sql)?;
            if write {
                db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;").map_err(sql)?;
            }
            Ok(db)
        })?;
        let version = db
            .query_row("PRAGMA user_version", [], |row| row.get::<_, u64>(0))
            .map_err(sql)?;
        if version < 3 && write {
            db.execute_batch("PRAGMA journal_mode=WAL;").map_err(sql)?;
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(sql)?;
            let current = tx.query_row("PRAGMA user_version", [], |row| row.get::<_,u64>(0)).map_err(sql)?;
            if current == 0 {
                tx.execute_batch(include_str!("schema.sql")).map_err(sql)?;
            }
            if current < 2 {
                tx.execute_batch(include_str!("context_rows.sql")).map_err(sql)?;
            }
            if current < 3 {
                tx.execute_batch(include_str!("history.sql")).map_err(sql)?;
            } else if current > 3 {
                return Err(ErrorKind::InvalidData.into());
            }
            tx.commit().map_err(sql)?;
        } else if version == 0 {
            return Ok(None);
        } else if version > 3 {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("Unsupported child database version {version}"),
            ));
        }
        Ok(Some(db))
    }

    pub fn snapshot(&self, parent: &str) -> io::Result<ByConversation> {
        let mut parents = ByConversation::new();
        let Some(db) = self.connect(false)? else {
            return Ok(parents);
        };
        let mut statement = db
            .prepare("SELECT id, record FROM child_task WHERE parent_id = ? ORDER BY id")
            .map_err(sql)?;
        let rows = statement
            .query_map([parent], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(sql)?;
        for row in rows {
            let (id, record) = row.map_err(sql)?;
            parents
                .entry(parent.to_owned())
                .or_default()
                .insert(id, serde_json::from_str(&record)?);
        }
        Ok(parents)
    }

    pub(super) fn document(&self) -> io::Result<Value> {
        self.read_document(None)
    }

    pub(super) fn parent_document(&self, parent: &str) -> io::Result<Value> {
        self.read_document(Some(parent))
    }

    fn read_document(&self, parent: Option<&str>) -> io::Result<Value> {
        let mut document = json!({"version":1,"tasks":{},"states":{}});
        let Some(mut db) = self.connect(false)? else {
            return Ok(document);
        };
        let tx = db.transaction().map_err(sql)?;
        let queries = if parent.is_some() {
            [("tasks", "SELECT id, record FROM child_task WHERE parent_id=?"),
             ("states", "SELECT parent_id, state FROM child_state WHERE parent_id=?")]
        } else {
            [("tasks", "SELECT id, record FROM child_task"),
             ("states", "SELECT parent_id, state FROM child_state")]
        };
        for (key, query) in queries {
            let mut statement = tx.prepare(query).map_err(sql)?;
            let rows = statement
                .query_map(rusqlite::params_from_iter(parent), |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(sql)?;
            for row in rows {
                let (id, value) = row.map_err(sql)?;
                document[key][id] = serde_json::from_str(&value)?;
            }
        }
        tx.commit().map_err(sql)?;
        Ok(document)
    }

    pub(super) fn store(&self, document: &Value) -> io::Result<()> {
        self.store_with_context(document, None)
    }

    pub(super) fn store_with_context(
        &self,
        document: &Value,
        context: Option<&mut Context>,
    ) -> io::Result<()> {
        self.store_checkpoint(document, context, None)
    }

    pub(super) fn store_checkpoint(
        &self,
        document: &Value,
        context: Option<&mut Context>,
        output: Option<(&Value, &Value)>,
    ) -> io::Result<()> {
        self.store_context_and_history(document, context, output, None)
    }

    pub(super) fn store_consumed_work(
        &self,
        document: &Value,
        context: &mut Context,
        parent: &Parent,
        checkpoints: &[Checkpoint],
    ) -> io::Result<()> {
        self.store_context_and_history(document, Some(context), None, Some((parent, checkpoints)))
    }

    fn store_context_and_history(
        &self,
        document: &Value,
        context: Option<&mut Context>,
        output: Option<(&Value, &Value)>,
        history: Option<(&Parent, &[Checkpoint])>,
    ) -> io::Result<()> {
        let mut db = self.connect(true)?.ok_or(ErrorKind::NotFound)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        let tasks = document["tasks"]
            .as_object()
            .ok_or(ErrorKind::InvalidData)?;
        let states = document["states"]
            .as_object()
            .ok_or(ErrorKind::InvalidData)?;
        for (id, record) in tasks {
            let parent = checked_parent(id, record).ok_or(ErrorKind::InvalidData)?;
            tx.execute(
                "INSERT INTO child_task(id, parent_id, record) VALUES(?, ?, ?)
                 ON CONFLICT(id) DO UPDATE SET record=excluded.record
                 WHERE child_task.parent_id=excluded.parent_id AND child_task.record<>excluded.record",
                params![id, parent, record.to_string()],
            ).map_err(sql)?;
        }
        for (parent, state) in states {
            tx.execute(
                "INSERT INTO child_state VALUES(?, ?)
                 ON CONFLICT(parent_id) DO UPDATE SET state=excluded.state
                 WHERE child_state.state<>excluded.state",
                params![parent, state.to_string()],
            )
            .map_err(sql)?;
        }
        if let Some(context) = context.as_deref() {
            write_context(&tx, context)?;
            let id = context.document["task_id"].as_str().ok_or(ErrorKind::InvalidData)?;
            if let Some((parent, checkpoints)) = history {
                let record = tasks.get(id).ok_or(ErrorKind::InvalidData)?;
                history::publish(&tx, parent, id, &record["final_result"], checkpoints)?;
            }
            if let Some((event, output)) = output {
                activity::append(&tx, id, event)?;
                tx.execute(
                    "UPDATE child_task SET output=? WHERE id=?",
                    params![output.to_string(), id],
                )
                .map_err(sql)?;
            }
        }
        tx.commit().map_err(sql)?;
        if let Some(context) = context { context.mark_saved(); }
        Ok(())
    }

    pub(super) fn context(&self, task_id: &str) -> io::Result<Option<Value>> {
        check_id(task_id)?;
        let Some(mut db) = self.connect(false)? else { return Ok(None); };
        let tx = db.transaction().map_err(sql)?;
        context_rows::read(&tx, task_id)
    }

    pub(super) fn stats(&self, task_id: &str) -> io::Result<Option<Value>> {
        self.task_value(task_id, "SELECT stats FROM child_task WHERE id=?")
    }

    fn task_value(&self, task_id: &str, query: &str) -> io::Result<Option<Value>> {
        check_id(task_id)?;
        self.connect(false)?
            .map(|db| {
                db.query_row(query, [task_id], |row| row.get::<_, Option<String>>(0))
                    .optional()
                    .map_err(sql)?
                    .flatten()
                    .map(|value| serde_json::from_str(&value).map_err(io::Error::from))
                    .transpose()
            })
            .transpose()
            .map(Option::flatten)
    }

    pub(super) fn save_context(&self, context: &mut Context) -> io::Result<()> {
        let mut db = self.connect(true)?.ok_or(ErrorKind::NotFound)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
        write_context(&tx, context)?;
        tx.commit().map_err(sql)?;
        context.mark_saved();
        Ok(())
    }

    pub(super) fn append_activity(&self, task_id: &str, event: &Value) -> io::Result<()> {
        check_id(task_id)?;
        let mut db = self.connect(true)?.ok_or(ErrorKind::NotFound)?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql)?;
        activity::append(&tx, task_id, event)?;
        tx.commit().map_err(sql)
    }

    pub(super) fn activity(
        &self,
        task_id: &str,
        offset: Option<u64>,
        before: Option<u64>,
        limit: usize,
    ) -> io::Result<ActivityPage> {
        check_id(task_id)?;
        let Some(mut db) = self.connect(false)? else {
            return Ok(activity::empty(offset, before));
        };
        let tx = db.transaction().map_err(sql)?;
        let page = activity::read_database_page(&tx, task_id, offset, before, limit)?;
        tx.commit().map_err(sql)?;
        Ok(page)
    }
}

pub(super) fn sql(error: rusqlite::Error) -> io::Error {
    io::Error::other(error)
}

pub(super) fn checked_parent(id: &str, record: &Value) -> Option<String> {
    (valid_task_id(id) && record["task_id"] == id)
        .then(|| normalize_conversation(record["conversation_id"].as_str()?))?
}

fn check_id(id: &str) -> io::Result<()> {
    if valid_task_id(id) {
        Ok(())
    } else {
        Err(ErrorKind::InvalidInput.into())
    }
}

pub(super) fn write_context(db: &Connection, context: &Context) -> io::Result<()> {
    let doc = &context.document;
    let id = doc["task_id"].as_str().ok_or(ErrorKind::InvalidData)?;
    check_id(id)?;
    context_rows::write(db,id,doc,context.persisted_messages,context.rewrite_history)?;
    let stats = doc["stats"]
        .as_object()
        .map(|stats| Value::Object(stats.clone()).to_string());
    let changed = db
        .execute(
            "UPDATE child_task SET stats=COALESCE(?, stats) WHERE id=?",
            params![stats, id],
        )
        .map_err(sql)?;
    if changed != 1 {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(())
}
