use crate::ExecutionPolicy;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    digest,
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use uuid::Uuid;

type Result<T> = io::Result<T>;
#[derive(Clone)]
pub struct DeviceStore(Arc<Mutex<Connection>>);
#[derive(Clone, Serialize)]
pub struct DeviceInfo {
    pub relay: String,
    pub id: String,
    pub name: String,
    pub role: String,
    pub fingerprint: String,
}
#[derive(Clone, Serialize)]
pub struct Share {
    pub id: String,
    #[serde(skip)]
    pub activation: String,
    pub name: String,
    pub path: PathBuf,
}

impl DeviceStore {
    pub fn open(directory: &Path) -> Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(directory)?;
        let meta = fs::symlink_metadata(directory)?;
        if !meta.is_dir() {
            return Err(io::Error::other("Device data directory is invalid"));
        }
        let path = directory.join("device.sqlite3");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if meta.permissions().mode() & 0o077 != 0 {
                return Err(io::Error::other("Device directory must be private (0700)"));
            }
            match fs::symlink_metadata(&path) {
                Ok(m) if !m.is_file() => return Err(io::Error::other("Invalid device database")),
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .open(&path)?;
        }
        let db = Connection::open(path).map_err(io::Error::other)?;
        db.busy_timeout(Duration::from_secs(5))
            .map_err(io::Error::other)?;
        db.execute_batch("PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS identity(slot INTEGER PRIMARY KEY CHECK(slot=1), relay TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL, role TEXT NOT NULL, secret BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS policy(slot INTEGER PRIMARY KEY CHECK(slot=1), direct INTEGER NOT NULL, single INTEGER NOT NULL);
            INSERT OR IGNORE INTO policy VALUES(1,0,0);
            CREATE TABLE IF NOT EXISTS shares(id TEXT PRIMARY KEY,name TEXT NOT NULL,path TEXT UNIQUE NOT NULL);
            CREATE TABLE IF NOT EXISTS project_read_versions(scope TEXT NOT NULL,topic TEXT NOT NULL,version TEXT NOT NULL,PRIMARY KEY(scope,topic));
            CREATE TABLE IF NOT EXISTS project_receipts(scope TEXT NOT NULL,call TEXT NOT NULL,hash BLOB NOT NULL,result TEXT,PRIMARY KEY(scope,call));
            CREATE TABLE IF NOT EXISTS runner_share_ids(path TEXT PRIMARY KEY, id TEXT UNIQUE NOT NULL);
            CREATE TABLE IF NOT EXISTS share_namespace(slot INTEGER PRIMARY KEY CHECK(slot=1), value TEXT NOT NULL);
            INSERT OR IGNORE INTO share_namespace VALUES(1,lower(hex(randomblob(16))));
            CREATE TABLE IF NOT EXISTS grants(source TEXT NOT NULL,relay TEXT NOT NULL,peer_key TEXT NOT NULL,share TEXT NOT NULL,PRIMARY KEY(source,relay,peer_key,share));
            CREATE TABLE IF NOT EXISTS remote_disconnect_notices(workspace TEXT NOT NULL, conversation TEXT NOT NULL, id TEXT PRIMARY KEY, device TEXT NOT NULL, label TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS remote_bindings(workspace TEXT NOT NULL,conversation TEXT NOT NULL,binding TEXT NOT NULL,PRIMARY KEY(workspace,conversation));
            CREATE TABLE IF NOT EXISTS paused_remote_bindings(workspace TEXT NOT NULL,conversation TEXT NOT NULL,relay TEXT NOT NULL,peer_key TEXT NOT NULL,share TEXT NOT NULL,binding TEXT NOT NULL,expires INTEGER NOT NULL,PRIMARY KEY(workspace,conversation,relay,peer_key,share));
            CREATE TABLE IF NOT EXISTS grant_labels(
              id TEXT UNIQUE NOT NULL DEFAULT(lower(hex(randomblob(16)))),
              source TEXT NOT NULL,relay TEXT NOT NULL,peer_key TEXT NOT NULL,share TEXT NOT NULL,
              device_name TEXT NOT NULL,workspace_name TEXT NOT NULL,
              PRIMARY KEY(source,relay,peer_key,share),
              FOREIGN KEY(source,relay,peer_key,share) REFERENCES grants ON DELETE CASCADE);
            INSERT OR IGNORE INTO grant_labels(source,relay,peer_key,share,device_name,workspace_name)
              SELECT source,relay,peer_key,share,peer_key,share FROM grants;").map_err(io::Error::other)?;
        Ok(Self(Arc::new(Mutex::new(db))))
    }
    pub(crate) fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0
            .lock()
            .map_err(|_| io::Error::other("Device store unavailable"))
    }
    pub(crate) fn save_binding(
        &self,
        relay: &str,
        id: &str,
        name: &str,
        role: &str,
        key: &[u8],
    ) -> Result<()> {
        self.db()?
            .execute(
                "INSERT INTO identity VALUES(1,?,?,?,?,?)",
                params![relay, id, name, role, key],
            )
            .map_err(io::Error::other)?;
        Ok(())
    }
    /// Host workspace publications from an earlier pairing cannot reappear after forget.
    pub fn share_namespace(&self) -> Result<String> {
        self.db()?
            .query_row("SELECT value FROM share_namespace WHERE slot=1", [], |r| {
                r.get(0)
            })
            .map_err(io::Error::other)
    }
    pub fn forget(&self) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction().map_err(io::Error::other)?;
        tx.execute_batch("DELETE FROM grants; DELETE FROM identity; UPDATE policy SET direct=0,single=0; DELETE FROM shares; DELETE FROM runner_share_ids; DELETE FROM project_read_versions; DELETE FROM project_receipts; UPDATE share_namespace SET value=lower(hex(randomblob(16))) WHERE slot=1;").map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)
    }
    pub fn info(&self) -> Result<Option<DeviceInfo>> {
        let row: Option<(String, String, String, String, Vec<u8>)> = self
            .db()?
            .query_row(
                "SELECT relay,id,name,role,secret FROM identity WHERE slot=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(io::Error::other)?;
        row.map(|(relay, id, name, role, key)| {
            Ok(DeviceInfo {
                relay,
                id,
                name,
                role,
                fingerprint: fingerprint(pair(&key)?.public_key().as_ref()),
            })
        })
        .transpose()
    }
    pub(crate) fn sign(&self, device: &DeviceInfo, challenge: &str) -> Result<String> {
        let key: Vec<u8> = self
            .db()?
            .query_row(
                "SELECT secret FROM identity WHERE id=? AND relay=?",
                params![device.id, device.relay],
                |r| r.get(0),
            )
            .map_err(io::Error::other)?;
        let message = format!(
            "astrion-device-v1\n{}\n{}\n{}",
            device.relay, device.id, challenge
        );
        Ok(URL_SAFE_NO_PAD.encode(pair(&key)?.sign(message.as_bytes()).as_ref()))
    }
    pub fn policy(&self) -> Result<ExecutionPolicy> {
        self.db()?
            .query_row("SELECT direct,single FROM policy WHERE slot=1", [], |r| {
                Ok(ExecutionPolicy {
                    allow_direct: r.get(0)?,
                    allow_single_full_access: r.get(1)?,
                })
            })
            .map_err(io::Error::other)
    }
    pub fn set_policy(&self, policy: ExecutionPolicy) -> Result<()> {
        self.db()?
            .execute(
                "UPDATE policy SET direct=?,single=? WHERE slot=1",
                params![policy.allow_direct, policy.allow_single_full_access],
            )
            .map_err(io::Error::other)?;
        Ok(())
    }
    pub fn add_share(&self, name: &str, path: &Path) -> Result<Share> {
        if name.trim().is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
            return Err(io::Error::other("Invalid workspace name"));
        }
        let path = path.canonicalize()?;
        if !path.is_dir() {
            return Err(io::Error::other("Workspace must be a directory"));
        }
        let text = path
            .to_str()
            .ok_or_else(|| io::Error::other("Workspace path must be UTF-8"))?;
        let mut db = self.db()?;
        let tx = db.transaction().map_err(io::Error::other)?;
        let activation: String = tx.query_row(
            "INSERT INTO shares(id,name,path) VALUES(?,?,?) ON CONFLICT(path) DO UPDATE SET name=excluded.name RETURNING id",
            params![Uuid::new_v4().simple().to_string(), name, text], |r| r.get(0),
        ).map_err(io::Error::other)?;
        let id = tx
            .query_row(
                "SELECT COALESCE((SELECT id FROM runner_share_ids WHERE path=?), ?)",
                params![text, activation],
                |r| r.get(0),
            )
            .map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)?;
        Ok(Share {
            id,
            activation,
            name: name.into(),
            path,
        })
    }
    pub fn shares(&self) -> Result<Vec<Share>> {
        let db = self.db()?;
        let mut q = db
            .prepare("SELECT COALESCE(saved.id,s.id),s.name,s.path,s.id FROM shares s LEFT JOIN runner_share_ids saved USING(path) ORDER BY s.name,1")
            .map_err(io::Error::other)?;
        q.query_map([], |r| {
            Ok(Share {
                id: r.get(0)?,
                activation: r.get(3)?,
                name: r.get(1)?,
                path: PathBuf::from(r.get::<_, String>(2)?),
            })
        })
        .map_err(io::Error::other)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(io::Error::other)
    }
    pub fn unshare(&self, id: &str) -> Result<bool> {
        let mut db = self.db()?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(io::Error::other)?;
        // Keep the first published ID for this registered path. Existing databases
        // already use the first activation as their public workspace ID.
        tx.execute(
            "INSERT INTO runner_share_ids(path,id) SELECT path,id FROM shares WHERE id=? ON CONFLICT(path) DO NOTHING",
            [id],
        ).map_err(io::Error::other)?;
        let removed = tx
            .execute(
                "DELETE FROM shares WHERE path=(SELECT path FROM runner_share_ids WHERE id=?)",
                [id],
            )
            .map_err(io::Error::other)?;
        tx.commit().map_err(io::Error::other)?;
        Ok(removed == 1)
    }
}
pub(crate) fn new_key() -> Result<Vec<u8>> {
    Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
        .map(|key| key.as_ref().to_vec())
        .map_err(|_| io::Error::other("Cannot create device identity"))
}
pub(crate) fn pair(bytes: &[u8]) -> Result<Ed25519KeyPair> {
    Ed25519KeyPair::from_pkcs8(bytes).map_err(|_| io::Error::other("Invalid device identity"))
}
pub(crate) fn fingerprint(key: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, key).as_ref())
}
