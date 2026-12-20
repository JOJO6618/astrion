//! Apply a specific controller-approved edit inside the receiver's published directory.
use super::{
    file_mutation::{Operation, WRITE_NAME, transaction::Destination},
    read_file::ReadFile,
    shared_read::{relative_path, version_key},
};
use astrion_remote_device::{
    edit_authorization::{EditAuthorization, FileVersion},
    identity::DeviceStore,
    link::RemoteWorkspace,
    session::Binding,
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::{
    io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

fn invalid() -> io::Error {
    io::Error::other("文件修改请求与其授权不匹配。")
}

pub(super) fn editable_path(path: &Path) -> bool {
    !path.components().any(|part| {
        [".git", ".astrion"]
            .iter()
            .any(|name| part.as_os_str().eq_ignore_ascii_case(name))
    })
}

pub(super) fn execute(
    root: &Path,
    data: &Path,
    store: &DeviceStore,
    share: &str,
    runner: bool,
    request: &Value,
) -> io::Result<Value> {
    let binding = request_binding(store, share, request)?;
    if request["operation"] == "file_edit_archive" {
        let call = request["operation_id"].as_str().ok_or_else(invalid)?;
        let offset = request["offset"].as_u64().ok_or_else(invalid)?;
        return super::edit_archive::ArchiveKey::new(&binding, call)?.chunk(root, offset);
    }
    apply(root, data, store, share, runner, request, &binding)
}

pub(super) fn request_binding(store: &DeviceStore, share: &str, request: &Value) -> io::Result<Binding> {
    let device = store.info()?.ok_or_else(invalid)?;
    let peer = URL_SAFE_NO_PAD
        .decode(request["_peer"].as_str().ok_or_else(invalid)?)
        .map_err(io::Error::other)?;
    let binding = Binding {
        id: Uuid::parse_str(request["binding_id"].as_str().ok_or_else(invalid)?)
            .map_err(io::Error::other)?
            .to_string(),
        source: String::new(),
        relay: device.relay,
        controller: URL_SAFE_NO_PAD.encode(digest(&SHA256, &peer)),
        target: RemoteWorkspace {
            device: device.id,
            fingerprint: device.fingerprint,
            share: share.into(),
            device_name: device.name,
            name: request["workspace_name"]
                .as_str()
                .unwrap_or_default()
                .into(),
        },
        public_key: String::new(),
        activation: request["activation"].as_str().map(str::to_owned),
        grant_id: None,
        browser_available: false,
        process_available: false,
        worktree: serde_json::from_value(request["worktree"].clone())?,
        policy: store.policy()?,
        environment: serde_json::from_value(request["environment"].clone())?,
    };
    binding.environment.check(binding.policy)?;
    Ok(binding)
}

pub(crate) fn archive_skill(
    store: &DeviceStore,
    share: &str,
    runner: bool,
    request: &Value,
    archive: impl FnOnce(&str) -> io::Result<Value>,
) -> io::Result<Value> {
    let binding = request_binding(store, share, request)?;
    let proof = authorize(request, &binding)?;
    if proof.tool != "create_skill" {
        return Err(invalid());
    }
    let source = relative_path(&request["arguments"], "source_dir")?;
    if !editable_path(Path::new(source)) {
        return Err(invalid());
    }
    store.project_call(share, request, "", true, runner, |_| {
        Ok((
            archive(source)
                .unwrap_or_else(|error| json!({"success":false,"error":error.to_string()})),
            Value::Null,
        ))
    })
}

pub(super) fn apply(
    root: &Path,
    data: &Path,
    store: &DeviceStore,
    share: &str,
    runner: bool,
    request: &Value,
    active_binding: &astrion_remote_device::session::Binding,
) -> io::Result<Value> {
    if active_binding.target.share != share {
        return Err(invalid());
    }
    let proof = authorize(request, active_binding)?;
    let args = &request["arguments"];
    let archive = super::edit_archive::ArchiveKey::new(active_binding, &proof.call)?;
    if request["child_directory"] != args["_child_directory"] { return Err(invalid()); }
    let execution = super::shared_worktree::child_directory(root, request, false)?;
    super::shared_read::check_data(&execution, relative_path(args, "file_path")?, &active_binding.environment.execution_mode)?;
    let reader = ReadFile::open_registered(&execution, data)?;
    let path = reader
        .checked_relative_path(relative_path(args, "file_path")?)
        .map_err(io::Error::other)?;
    if !editable_path(&path) {
        return Err(invalid());
    }
    let key = version_key(request, &path);
    store.project_call(share, request, &key, true, runner, |saved| {
        authorize(request, active_binding)?;
        let unchanged = || json!({"success":false,"error_code":"remote_version_changed","error":"目标文件或预读版本已变化，请重新读取后编辑。"});
        if matches!(&proof.expected, FileVersion::Sha256(sha) if saved["sha256"].as_str() != Some(sha)) {
            return Ok((unchanged(), Value::Null));
        }
        let op = Operation::parse(&proof.tool, args.as_object().ok_or_else(invalid)?).map_err(io::Error::other)?;
        let create = proof.tool == WRITE_NAME && proof.expected == FileVersion::Missing;
        let apply = || -> Result<(Value, Value), String> {
            let dest = Destination::open(&reader.0, &path, create)?;
            let before = dest.read(Some(super::file_mutation::edit::MAX_INPUT_BYTES))?;
            let version = before.as_deref().map_or(FileVersion::Missing, |raw| FileVersion::Sha256(STANDARD.encode(digest(&SHA256, raw))));
            if version != proof.expected { return Ok((unchanged(), Value::Null)); }
            if before.as_deref().is_some_and(|raw| raw.contains(&0) || std::str::from_utf8(raw).is_err()) {
                return Err("目标文件不是可编辑的 UTF-8 文本。".into());
            }
            let mut version = Value::Null;
            let mut receipt = None;
            let mut result = op.commit(&reader.0, &path, dest, before, Some(&mut receipt), |raw| {
                version = json!({"sha256":STANDARD.encode(digest(&SHA256, raw))});
            })?;
            if let Some(mut edit) = receipt {
                edit.path = execution.strip_prefix(root).map_err(|error| error.to_string())?.join(edit.path);
                match archive.record(root, data, active_binding, edit) {
                    Ok(metadata) => result["edit_archive"] = metadata,
                    Err(error) => result["history_error"] = json!(error.to_string()),
                }
            }
            if let Some(fields) = result.as_object_mut() {
                // A remote tool result travels through a bounded encrypted channel.
                fields.remove("original_file");
                fields.remove("new_file");
                fields.remove("details");
                if fields.get("success") == Some(&Value::Bool(true)) { fields.insert("version".into(), version.clone()); }
            }
            Ok((result, version))
        };
        Ok(apply().unwrap_or_else(|error| (json!({"success":false,"error":error}), Value::Null)))
    })
}

pub(super) fn authorize(request: &Value, active_binding: &Binding) -> io::Result<EditAuthorization> {
    let proof: EditAuthorization = serde_json::from_value(request["authorization"].clone())?;
    let args = &request["arguments"];
    let peer = request["_peer"].as_str().ok_or_else(invalid)?;
    let recipient = request["_recipient"].as_str().ok_or_else(invalid)?;
    let signature = request["signature"].as_str().ok_or_else(invalid)?;
    let activation = Uuid::parse_str(request["activation"].as_str().ok_or_else(invalid)?)
        .map_err(io::Error::other)?;
    let share_id = Uuid::parse_str(&active_binding.target.share).map_err(io::Error::other)?;
    if request["operation"] != proof.tool
        || request["binding_id"] != proof.binding.to_string()
        || request["operation_id"] != proof.call
        || request["worktree"] != serde_json::to_value(&proof.worktree)?
        || request["environment"] != serde_json::to_value(&proof.environment)?
    {
        return Err(invalid());
    }
    // Match the reviewed request to the authenticated peer and current publication.
    if active_binding.id != proof.binding.to_string()
        || active_binding.target.device != recipient
        || active_binding.environment != proof.environment
        || active_binding.activation.as_deref() != request["activation"].as_str()
    {
        return Err(invalid());
    }
    let verify = || {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_secs();
        proof.verify(
            peer,
            &active_binding.controller,
            recipient,
            share_id,
            activation,
            args,
            now,
            signature,
        )
    };
    verify()?;
    Ok(proof)
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/approved_file_transaction.rs"]
mod tests;
