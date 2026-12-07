//! File history belongs to the instruction that launched a mutation. Capture handles never
//! acquire the runtime Store, so a process may settle while its owner is being stopped.
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use cap_fs_ext::MetadataExt;
use cap_std::fs::Dir;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{
    Runtime, RuntimeError, Store, files, mutations, open_data_directory, python_bool,
    transaction::{self, Checkout, FileState},
};

pub(super) const MANIFEST: &str = "edits.json";
const BLOBS: &str = "contents";

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Version {
    pub digest: String,
    pub mode: Option<u32>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Edit {
    pub anchor: String,
    pub root: PathBuf,
    pub identity: (u64, u64),
    #[serde(default)]
    pub checkout: Option<Checkout>,
    pub path: String,
    pub before: Option<Version>,
    pub after: Option<Version>,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct History {
    pub edits: Vec<Edit>,
    pub pending: BTreeMap<String, Vec<Edit>>,
}

pub(super) fn actor_dir(session: &Dir, actor: &str, create: bool) -> io::Result<Option<Dir>> {
    if actor.is_empty()
        || actor.len() > 160
        || !actor
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(io::Error::other("Invalid versioning actor"));
    }
    let Some(actors) = files::child(session, "actors", create)? else {
        return Ok(None);
    };
    files::child(&actors, actor, create)
}

pub(super) fn history(dir: &Dir) -> io::Result<History> {
    Ok(files::read_json(dir, MANIFEST)?.unwrap_or_default())
}

fn hash(bytes: &[u8]) -> String {
    digest(&SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn persist(dir: &Dir, state: Option<FileState>) -> io::Result<Option<Version>> {
    let Some(state) = state else { return Ok(None) };
    let name = hash(&state.bytes);
    let blobs = files::child(dir, BLOBS, true)?.expect("created blob directory");
    if !blobs.try_exists(&name)? {
        files::write(&blobs, &name, &state.bytes)?;
    }
    Ok(Some(Version {
        digest: name,
        mode: state.mode,
    }))
}

pub(super) fn load(dir: &Dir, version: &Option<Version>) -> io::Result<Option<FileState>> {
    let Some(version) = version else {
        return Ok(None);
    };
    if version.digest.len() != 64 || !version.digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::Error::other("Invalid backup digest"));
    }
    let blobs = files::child(dir, BLOBS, false)?
        .ok_or_else(|| io::Error::other("Missing backup contents"))?;
    let bytes = files::read(&blobs, &version.digest)?
        .ok_or_else(|| io::Error::other("Missing backup file"))?;
    if hash(&bytes) != version.digest {
        return Err(io::Error::other("Backup checksum mismatch"));
    }
    Ok(Some(FileState::workspace(bytes, version.mode)))
}

#[derive(Clone)]
pub(crate) struct ActorCapture {
    session: Arc<Dir>,
    records: Arc<Dir>,
    data: PathBuf,
    actor: String,
    anchor: String,
}

pub(crate) struct PendingEdit {
    capture: ActorCapture,
    token: String,
    root: Dir,
    // Cross-conversation exclusion for declared writes, including long-running shell commands.
    _locks: Vec<std::fs::File>,
}

impl ActorCapture {
    pub(crate) fn into_process_capture(self) -> crate::process_runtime::Capture {
        Box::new(move |root, paths| {
            let pending = self.begin(root, paths)?;
            Ok(Box::new(move || pending.finish().map(|()| None)))
        })
    }

    pub(crate) fn for_actor(
        store: &Store,
        workspace: &str,
        conversation: &str,
        actor: &str,
        anchor: &str,
    ) -> Result<Option<Self>, RuntimeError> {
        let db = mutations::database(store, workspace, conversation)?;
        let enabled = db
            .field(conversation, "metadata", "versioning")
            .map_err(RuntimeError::storage)?;
        if !enabled.is_some_and(|config| python_bool(&config["enabled"])) {
            return Ok(None);
        }
        if anchor.is_empty() {
            return Err(RuntimeError::new(
                409,
                "File mutation has no instruction anchor",
            ));
        }
        let dirs = mutations::Directories::open(store, workspace, conversation)?;
        Ok(Some(Self {
            session: Arc::new(dirs.session),
            records: Arc::new(dirs.records),
            data: store.data_dir.clone(),
            actor: actor.into(),
            anchor: anchor.into(),
        }))
    }

    pub(crate) fn for_main(store: &Store, task_id: &str) -> Result<Option<Self>, RuntimeError> {
        let task = store
            .tasks
            .get(task_id)
            .ok_or_else(RuntimeError::task_not_found)?;
        if task.actor_anchor.is_none() && !super::integration::eligible(task) {
            return Ok(None);
        }
        let anchor = task.actor_anchor.as_deref().unwrap_or_default();
        let capture = Self::for_actor(
            store,
            &task.workspace_id,
            &task.conversation_id,
            "main",
            anchor,
        )?;
        if let Some(capture) = &capture
            && !mutations::has_before_checkpoint(&capture.session, anchor)?
        {
            return Err(RuntimeError::new(
                409,
                "Instruction checkpoint is missing; file mutation was not started",
            ));
        }
        Ok(capture)
    }

    pub(crate) fn for_child(
        runtime: &Runtime,
        workspace: &str,
        conversation: &str,
        actor: &str,
        anchor: &str,
    ) -> Result<Option<Self>, RuntimeError> {
        let store = runtime.store()?;
        Self::for_actor(&store, workspace, conversation, actor, anchor)
    }

    pub(crate) fn begin(&self, root: &Path, paths: &[String]) -> io::Result<PendingEdit> {
        if paths.is_empty() {
            return Err(io::Error::other("Missing declared file path"));
        }
        let root_dir = open_data_directory(root)?;
        let identity = directory_id(&root_dir)?;
        let _lock = files::lock(&self.session)?;
        let dir = actor_dir(&self.session, &self.actor, true)?.expect("created actor directory");
        let mut paths = paths.to_vec();
        paths.sort();
        paths.dedup();
        let mut locks = Vec::new();
        let mut edits = Vec::new();
        for path in paths {
            transaction::validate_path(&path, true)?;
            let absolute = root.join(&path);
            if absolute.starts_with(&self.data) {
                return Err(io::Error::other("Cannot snapshot runtime data"));
            }
            locks.push(path_lock(&self.records, &absolute)?);
            let checkout = Checkout::capture(root, &path)?;
            let before = transaction::capture(&root_dir, &path, true)?;
            checkout.check(root, &path)?;
            if directory_id(&open_data_directory(root)?)? != identity {
                return Err(io::Error::other(
                    "Execution directory changed while capturing file state",
                ));
            }
            let before = persist(&dir, before)?;
            edits.push(Edit {
                anchor: self.anchor.clone(),
                root: root.to_owned(),
                identity,
                checkout: Some(checkout),
                path,
                before,
                after: None,
            });
        }
        let token = Uuid::new_v4().to_string();
        let mut archive = history(&dir)?;
        archive.pending.insert(token.clone(), edits);
        files::write_json(&dir, MANIFEST, &archive)?;
        Ok(PendingEdit {
            capture: self.clone(),
            token,
            root: root_dir,
            _locks: locks,
        })
    }
}

pub(super) fn path_lock_key(path: &Path) -> String {
    // Use the same lock for Git and native Windows paths and for case aliases,
    // including a name that did not exist when a command took its before snapshot.
    if cfg!(any(target_os = "macos", windows)) {
        hash(
            crate::project_git::path_for_git(path)
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/")
                .to_uppercase()
                .to_lowercase()
                .as_bytes(),
        )
    } else {
        hash(path.as_os_str().as_encoded_bytes())
    }
}

pub(super) fn path_lock(records: &Dir, absolute: &Path) -> io::Result<std::fs::File> {
    let dir = files::child(records, "file_locks", true)?.expect("created lock directory");
    files::try_lock_file(&dir, &path_lock_key(absolute))
}

pub(super) fn directory_id(dir: &Dir) -> io::Result<(u64, u64)> {
    let meta = dir.dir_metadata()?;
    Ok((meta.dev(), meta.ino()))
}

impl PendingEdit {
    pub(crate) fn finish(self) -> io::Result<()> {
        let _lock = files::lock(&self.capture.session)?;
        let dir = actor_dir(&self.capture.session, &self.capture.actor, false)?
            .ok_or_else(|| io::Error::other("Missing actor archive"))?;
        let mut archive = history(&dir)?;
        let pending = archive
            .pending
            .remove(&self.token)
            .ok_or_else(|| io::Error::other("Missing pending file backup"))?;
        for mut edit in pending {
            if directory_id(&open_data_directory(&edit.root)?)? != edit.identity {
                return Err(io::Error::other("Execution directory changed during write"));
            }
            let checkout = edit.checkout.as_ref().ok_or_else(|| {
                io::Error::other("The pending edit has no captured checkout identity")
            })?;
            checkout.check(&edit.root, &edit.path)?;
            let after = transaction::capture(&self.root, &edit.path, true)?;
            checkout.check(&edit.root, &edit.path)?;
            edit.after = persist(&dir, after)?;
            if edit.after != edit.before {
                archive.edits.push(edit);
            }
        }
        files::write_json(&dir, MANIFEST, &archive)
    }
}

pub(in crate::runtime) fn begin_native_edit(
    store: &Store,
    task: &str,
    root: &Path,
    raw: &str,
) -> Result<Option<PendingEdit>, RuntimeError> {
    let Some(capture) = ActorCapture::for_main(store, task)? else {
        return Ok(None);
    };
    let reader =
        crate::tools::read_file::ReadFile::open(root, &store.data_dir).map_err(super::storage)?;
    let path = reader
        .checked_relative_path(raw)
        .map_err(|error| RuntimeError::new(403, error))?;
    if path.components().any(|part| {
        part.as_os_str().eq_ignore_ascii_case(".astrion")
            || part.as_os_str().eq_ignore_ascii_case(".git")
    }) {
        return Ok(None);
    }
    let path = path
        .to_str()
        .ok_or_else(|| RuntimeError::bad_request("Invalid file path"))?
        .replace(std::path::MAIN_SEPARATOR, "/");
    if let Some(deploy) = store.process_resources.deployment() {
        let policy = super::super::host_policy::load_paths(deploy)?;
        if super::super::host_policy::forbidden_path(&root.join(&path), &policy)? {
            return Err(RuntimeError::new(
                403,
                "The file is protected by the Host sandbox",
            ));
        }
    }
    capture
        .begin(root, &[path])
        .map(Some)
        .map_err(super::storage)
}

pub(in crate::runtime) fn settle_native(pending: Option<PendingEdit>, mut result: Value) -> Value {
    if let Some(pending) = pending
        && let Err(error) = pending.finish()
    {
        result["success"] = json!(false);
        result["error"] = json!(format!("文件操作已执行，版本记录待核对：{error}"));
        result["code"] = json!("versioning_settlement_failed");
    }
    result
}
