//! File references granted by a Host user when submitting a message.

use std::{
    fs,
    path::{Path, PathBuf},
};

use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    http::StatusCode,
    routing::get,
};
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    process_runtime::FileMount,
    tools::{HostFileRoot, read_file::ReadFile},
    workspace_catalog::RegisteredWorkspace,
};

use super::{
    Runtime, RuntimeError, Store,
    host_policy::{forbidden_path, load_paths},
    store::{read_json, write_atomically},
    verify_workspace_binding,
};

pub(super) const GRANTS: &str = "host_file_attachments";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(super) struct Grant {
    path: PathBuf,
    identity: [u64; 2],
    signature: Vec<u8>,
}

pub(super) fn key(path: &Path) -> Result<hmac::Key, RuntimeError> {
    let value = if let Some(value) = read_json(path)? {
        serde_json::from_value::<[u8; 32]>(value).map_err(RuntimeError::storage)?
    } else {
        let mut bytes = [0; 32];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| RuntimeError::storage("Cannot generate attachment key"))?;
        write_atomically(path, &bytes)?;
        bytes
    };
    Ok(hmac::Key::new(hmac::HMAC_SHA256, &value))
}

impl Grant {
    fn signed_data(&self, workspace: &Path, conversation: &str) -> Vec<u8> {
        serde_json::to_vec(&(workspace, conversation, &self.path, self.identity))
            .expect("validated attachment paths are UTF-8")
    }

    fn verify(&self, store: &Store, workspace: &Path, conversation: &str) -> bool {
        hmac::verify(
            &store.attachment_key,
            &self.signed_data(workspace, conversation),
            &self.signature,
        )
        .is_ok()
    }

    fn seal(&mut self, store: &Store, workspace: &Path, conversation: &str) {
        self.signature = hmac::sign(
            &store.attachment_key,
            &self.signed_data(workspace, conversation),
        )
        .as_ref()
        .to_vec();
    }

    fn current_path(&self, store: &Store, policy: &Value) -> Option<PathBuf> {
        let canonical = self.path.canonicalize().ok()?;
        (allowed(&self.path, policy, &store.data_dir).unwrap_or(false)
            && allowed(&canonical, policy, &store.data_dir).unwrap_or(false)
            && ReadFile::attachment_identity(&self.path, &store.data_dir).ok()
                == Some(self.identity)
            && ReadFile::attachment_identity(&canonical, &store.data_dir).ok()
                == Some(self.identity))
        .then_some(canonical)
    }
}

fn allowed(path: &Path, policy: &Value, data: &Path) -> Result<bool, RuntimeError> {
    #[cfg(windows)]
    let policy_path = {
        let text = path.to_string_lossy();
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
    };
    #[cfg(not(windows))]
    let policy_path = path;
    Ok(!path.starts_with(data)
        && ReadFile::attachment_path_allowed(path)
        && !forbidden_path(policy_path.as_ref(), policy)?)
}

fn check_upload_policy(store: &Store) -> Result<(), RuntimeError> {
    let policy = crate::web_status::admin_policy(&store.data_dir, &Default::default())
        .map_err(RuntimeError::storage)?;
    if policy["ui_blocks"]["block_upload"] == true {
        return Err(RuntimeError::new(403, "管理员已禁用文件附加"));
    }
    Ok(())
}

fn policy(store: &Store) -> Result<Value, RuntimeError> {
    load_paths(
        store
            .process_resources
            .deployment()
            .ok_or_else(|| RuntimeError::new(422, "Host file attachments are unavailable"))?,
    )
}

pub(super) fn prepare(
    store: &Store,
    workspace: &Path,
    conversation: &str,
    payload: &Value,
) -> Result<Vec<Grant>, RuntimeError> {
    let Some(requested) = payload.get("host_files").filter(|value| !value.is_null()) else {
        return Ok(Vec::new());
    };
    let paths = requested
        .as_array()
        .filter(|paths| paths.len() <= 9)
        .ok_or_else(|| RuntimeError::bad_request("最多可发送 9 个 Host 文件"))?;
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    check_upload_policy(store)?;
    let policy = policy(store)?;
    let files = super::guidance::file_paths(payload);
    let mut grants = Vec::new();
    for raw in paths {
        let raw = raw
            .as_str()
            .filter(|raw| !raw.chars().any(char::is_control))
            .filter(|raw| Path::new(raw).is_absolute())
            .ok_or_else(|| RuntimeError::bad_request("无效的 Host 文件路径"))?;
        if !files.contains(&raw) {
            return Err(RuntimeError::bad_request("Host 文件必须随消息发送"));
        }
        let path = Path::new(raw);
        let real = path.canonicalize().map_err(|_| {
            RuntimeError::bad_request(format!("无法访问附件，请重新选择：{}", path.display()))
        })?;
        if !allowed(path, &policy, &store.data_dir)? || !allowed(&real, &policy, &store.data_dir)? {
            return Err(RuntimeError::new(403, "此路径受 Host 文件策略保护"));
        }
        let identity = ReadFile::attachment_identity(path, &store.data_dir).map_err(|_| {
            RuntimeError::bad_request(format!("无法访问附件，请重新选择：{}", path.display()))
        })?;
        if grants.iter().any(|grant: &Grant| grant.path == path) {
            continue;
        }
        let mut grant = Grant {
            path: path.to_owned(),
            identity,
            signature: Vec::new(),
        };
        grant.seal(store, workspace, conversation);
        grants.push(grant);
    }
    Ok(grants)
}

pub(super) fn merge(metadata: &mut Value, grants: Vec<Grant>) {
    if grants.is_empty() {
        return;
    }
    let mut entries = metadata[GRANTS].as_object().cloned().unwrap_or_default();
    for grant in grants {
        entries.insert(grant.path.to_string_lossy().into_owned(), json!(grant));
    }
    metadata[GRANTS] = Value::Object(entries);
}

pub(super) fn strip_from_document(document: &mut Value) {
    let Some(metadata) = document.get_mut("metadata").and_then(Value::as_object_mut) else {
        return;
    };
    metadata.remove(GRANTS);
    if let Some(queue) = metadata.get_mut(super::guidance::QUEUE) {
        for field in ["guidance", "pending"] {
            if let Some(items) = queue.get_mut(field).and_then(Value::as_array_mut) {
                for item in items.iter_mut().filter_map(Value::as_object_mut) {
                    item.remove(GRANTS);
                }
            }
        }
    }
}

pub(super) fn queued(
    store: &Store,
    workspace: &Path,
    conversation: &str,
    items: &[Value],
) -> Result<Vec<Grant>, RuntimeError> {
    let grants: Vec<Grant> = items
        .iter()
        .flat_map(|item| {
            serde_json::from_value::<Vec<Grant>>(item[GRANTS].clone()).unwrap_or_default()
        })
        .collect();
    if grants.is_empty() {
        return Ok(grants);
    }
    let policy = policy(store)?;
    Ok(grants
        .into_iter()
        .filter(|grant| {
            grant.verify(store, workspace, conversation)
                && grant.current_path(store, &policy).is_some()
        })
        .collect())
}

pub(super) fn for_native(
    store: &Store,
    workspace_id: &str,
    conversation: &str,
    path: &Path,
) -> Result<Option<HostFileRoot>, RuntimeError> {
    let (header, _) = store.header(workspace_id, conversation)?;
    let Some(entry) = header["metadata"][GRANTS].get(path.to_str().unwrap_or_default()) else {
        return Ok(None);
    };
    let workspace = &store.workspaces[workspace_id];
    let grant = serde_json::from_value::<Grant>(entry.clone())
        .ok()
        .filter(|grant| grant.path == path && grant.verify(store, workspace, conversation));
    let Some(grant) = grant else {
        return Ok(None);
    };
    if grant.current_path(store, &policy(store)?).is_none() {
        return Err(RuntimeError::bad_request("附件已移动或被替换，请重新选择"));
    }
    Ok(Some(HostFileRoot::Attachment {
        path: grant.path,
        identity: grant.identity,
    }))
}

/// A download may use an existing signed, single-file grant. Do not grant a
/// directory or reopen the path after checking the identity of the file.
pub(crate) fn download_granted(
    runtime: &Runtime, workspace_id: &str, workspace: &Path, conversation: &str, path: &Path,
) -> Result<Option<fs::File>, RuntimeError> {
    let store = runtime.store()?;
    verify_workspace_binding(&store, workspace_id, Some(workspace))?;
    let Some(HostFileRoot::Attachment { path, identity }) =
        for_native(&store, workspace_id, conversation, path)? else { return Ok(None) };
    let data = store.data_dir.clone();
    drop(store);
    ReadFile::open_attachment(&path, &data, identity).map(Some)
        .map_err(|_| RuntimeError::bad_request("附件不可用或已被替换"))
}

pub(super) fn for_process(
    store: &Store,
    workspace_id: &str,
    conversation: &str,
) -> Result<Vec<FileMount>, RuntimeError> {
    let (header, _) = store.header(workspace_id, conversation)?;
    let Some(entries) = header["metadata"][GRANTS]
        .as_object()
        .filter(|entries| !entries.is_empty())
    else {
        return Ok(Vec::new());
    };
    let policy = policy(store)?;
    let workspace = &store.workspaces[workspace_id];
    Ok(entries
        .values()
        .filter_map(|entry| serde_json::from_value::<Grant>(entry.clone()).ok())
        .filter(|grant| grant.verify(store, workspace, conversation))
        .filter_map(|grant| {
            let path = grant.current_path(store, &policy)?;
            if store.process_resources.data_guard().is_some_and(|guard| guard.check(&path).is_err()) { return None; }
            // The WSL command runner only mounts local Windows drive paths.
            #[cfg(windows)]
            crate::process_runtime::windows_plan::wsl_path(path.to_str()?).ok()?;
            Some(FileMount {
                path,
                identity: grant.identity,
            })
        })
        .filter(|mount| !mount.path.starts_with(workspace))
        .collect())
}

pub(super) fn refresh(
    store: &Store,
    workspace_id: &str,
    conversation: &str,
    path: &Path,
    identity: [u64; 2],
) -> Result<(), RuntimeError> {
    let (header, _) = store.header(workspace_id, conversation)?;
    let mut metadata = header["metadata"].clone();
    let mut grant = Grant {
        path: path.to_owned(),
        identity,
        signature: Vec::new(),
    };
    grant.seal(store, &store.workspaces[workspace_id], conversation);
    merge(&mut metadata, vec![grant]);
    let file = store.conversation_path(workspace_id, conversation)?;
    let mut db = crate::conversation_db::Database::open(file.parent().unwrap())
        .map_err(RuntimeError::storage)?;
    db.set_field(conversation, "metadata", GRANTS, &metadata[GRANTS])
        .map_err(RuntimeError::storage)
}

#[derive(Deserialize)]
struct Browse {
    directory: Option<PathBuf>,
}

pub fn browser_router(runtime: Runtime) -> Router {
    Router::new()
        .route("/api/host/file-attachments", get(browse))
        .with_state(runtime)
}

async fn browse(
    State(runtime): State<Runtime>,
    Extension(workspace): Extension<RegisteredWorkspace>,
    Query(query): Query<Browse>,
) -> (StatusCode, Json<Value>) {
    let result = tokio::task::spawn_blocking(move || {
        let store = runtime.store()?;
        verify_workspace_binding(&store, &workspace.id, Some(&workspace.path))?;
        check_upload_policy(&store)?;
        let policy = policy(&store)?;
        let data = store.data_dir.clone();
        drop(store);
        let root = query.directory.unwrap_or(workspace.path);
        if !root.is_absolute() || !allowed(&root, &policy, &data)? {
            return Err(RuntimeError::new(403, "此目录受 Host 文件策略保护"));
        }
        let directory = root.canonicalize().map_err(|_| RuntimeError::bad_request("无法打开目录"))?;
        if !allowed(&directory, &policy, &data)? {
            return Err(RuntimeError::new(403, "此目录受 Host 文件策略保护"));
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(&directory).map_err(|_| RuntimeError::bad_request("无法打开目录"))?.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else { continue; };
            if !(kind.is_dir() || kind.is_file()) || path.to_str().is_none() || !allowed(&path, &policy, &data)? { continue; }
            entries.push((!kind.is_dir(), entry.file_name().to_string_lossy().into_owned(), path));
        }
        entries.sort_unstable();
        let entries = entries.into_iter().map(|(file, name, path)| json!({"name":name,"path":path,"directory":!file})).collect::<Vec<_>>();
        Ok(json!({"success":true,"directory":directory,"parent":directory.parent(),"entries":entries}))
    }).await.unwrap_or_else(|_| Err(RuntimeError::storage("Host file picker interrupted")));
    match result {
        Ok(value) => (StatusCode::OK, Json(value)),
        Err(error) => (
            StatusCode::from_u16(error.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            Json(json!({"success":false,"error":error.message})),
        ),
    }
}

#[cfg(test)]
#[path = "../../../test/2026-11-29_Host文件引用/attachments.rs"]
mod tests;
