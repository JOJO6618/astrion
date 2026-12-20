use super::read_file::ReadFile;
use astrion_remote_device::{ExecutionPolicy, identity::DeviceStore, session::Environment};
use base64::{Engine, engine::general_purpose::STANDARD};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};
use std::{
    io,
    path::{Component, Path},
};

pub(super) fn relative_path<'a>(args: &'a Value, key: &str) -> io::Result<&'a str> {
    let path = args[key]
        .as_str()
        .ok_or_else(|| io::Error::other("Missing workspace path"))?;
    if path.trim() != path
        || path.is_empty()
        || Path::new(path)
            .components()
            .any(|p| !matches!(p, Component::Normal(_) | Component::CurDir))
    {
        return Err(io::Error::other("Use a relative workspace path"));
    }
    Ok(path)
}

pub(super) fn check_data(root: &Path, path: &str, mode: &str) -> io::Result<()> {
    if mode != "direct" && let Some(guard) = crate::process_runtime::data_guard::current() {
        guard.check(&root.join(path))?;
    }
    Ok(())
}

pub(crate) fn shared_project(
    root: &Path,
    data: &Path,
    store: &DeviceStore,
    share: &str,
    runner: bool,
    request: &Value,
) -> io::Result<Value> {
    let name = request["operation"].as_str().unwrap_or_default();
    if name == "project_receipt_status" {
        return store.project_call(share, request, "", false, runner, |_| {
            Err(io::Error::other("Receipt lookup must not invoke a project tool"))
        });
    }
    let policy = store.policy()?;
    if matches!(name, "enter_worktree" | "exit_worktree") {
        return super::shared_worktree::execute(root, store, share, runner, request);
    }
    if name == "remote_child_directory" {
        let binding = super::shared_edit::request_binding(store, share, request)?;
        super::shared_edit::authorize(request, &binding)?;
        let mut request = request.clone();
        request["child_directory"] = request["arguments"]["directory"].clone();
        super::shared_worktree::child_directory(root, &request, true)?;
        return Ok(json!({"success":true}));
    }
    if name == "worktree_view" {
        return super::shared_worktree::view(root, request);
    }
    if name == "worktree_check" {
        let _ = super::shared_worktree::execution_root(root, request)?;
        return Ok(json!({"success":true}));
    }
    if matches!(name, "write_file" | "edit_file" | "file_edit_archive") {
        return super::shared_edit::execute(root, data, store, share, runner, request);
    }
    if crate::knowledge::tool_access(name).is_some() {
        let env: Environment = serde_json::from_value(request["environment"].clone())?;
        env.check(policy)?;
        return crate::knowledge::Knowledge::open_registered(root, data)?
            .execute_shared(store, share, request, runner);
    }
    if matches!(name, "read_file" | "file_edit_precondition") && !request["binding_id"].is_null() {
        let environment: Environment = serde_json::from_value(request["environment"].clone())?;
        environment.check(policy)?;
        let args = &request["arguments"];
        let execution = super::shared_worktree::child_directory(root, request, false)?;
        check_data(&execution, relative_path(args, "path")?, &environment.execution_mode)?;
        let reader = ReadFile::open_registered(&execution, data)?;
        let path = reader
            .checked_relative_path(relative_path(args, "path")?)
            .map_err(io::Error::other)?;
        // A topic name cannot contain NUL. Keep topic versions and file versions disjoint.
        let key = version_key(request, &path);
        return store.project_call(share, request, &key, false, runner, |saved| {
            if name == "file_edit_precondition" {
                if !super::shared_edit::editable_path(&path) {
                    return Err(io::Error::other("不能修改版本库或 Astrion 内部记录。"));
                }
                let current = reader.file_version(&path)?;
                let result = match (saved.get("sha256").and_then(Value::as_str), current) {
                    (None, None) => json!({"success":true,"expected":"missing"}),
                    (Some(known), Some(hash)) if known == hash => {
                        json!({"success":true,"expected":{"sha256":hash}})
                    }
                    (None, Some(_)) => json!({"success":false,"error_code":"read_before_edit_required","error":"请先读取远端已有文件。"}),
                    _ => json!({"success":false,"error_code":"remote_version_changed","error":"目标文件自上次读取后已变更，请重新核对。"}),
                };
                // Checking a condition is not a read grant and cannot refresh a stale one.
                return Ok((result, Value::Null));
            }
            let mut version = Value::Null;
            let result = reader
                .run(args, |bytes| {
                    version = json!({"sha256":STANDARD.encode(digest(&SHA256, bytes))});
                })
                .unwrap_or_else(|error| json!({"success":false,"error":error}));
            Ok((result, version))
        });
    }
    shared_read(root, data, policy, request)
}

/// The registered root and device policy come from the receiving Host or Runner.
pub(super) fn version_key(request: &Value, path: &Path) -> String {
    if let Some(directory) = request["child_directory"].as_str() {
        let tree = request["worktree"].as_str().unwrap_or("");
        format!("child-file\0{tree}\0{directory}\0{}", path.to_string_lossy())
    } else if let Some(worktree) = request["worktree"].as_str() {
        format!("worktree\0{worktree}\0{}", path.to_string_lossy())
    } else {
        format!("file\0{}", path.to_string_lossy())
    }
}

pub(crate) fn shared_read(
    root: &Path,
    data: &Path,
    policy: ExecutionPolicy,
    request: &Value,
) -> io::Result<Value> {
    match request["operation"].as_str() {
        Some("workspace_policy") => Ok(json!({"success":true,"policy":policy})),
        Some("workspace_info") => {
            check_data(root, "AGENTS.md", "sandbox")?;
            let reader = ReadFile::open_registered(root, data)?;
            let rules =
                reader.execute(&json!({"path":"AGENTS.md","type":"read","max_chars":32000}));
            Ok(json!({"success":true,"policy":policy,"agents_md":rules["content"]}))
        }
        Some(operation @ ("git_summary" | "git_diff")) => {
            let options = serde_json::from_value(request["options"].clone())?;
            let execution = super::shared_worktree::execution_root(root, request)?;
            let reader = ReadFile::open_registered(&execution, data)?;
            let result = crate::project_git::shared_git(root, &execution, reader, operation == "git_diff", &options);
            Ok(json!({"success":true,"data":result}))
        }
        Some("view_image" | "view_video") => {
            let environment: Environment = serde_json::from_value(request["environment"].clone())?;
            environment.check(policy)?;
            let execution = super::shared_worktree::child_directory(root, request, false)?;
            check_data(&execution, relative_path(&request["arguments"], "path")?, &environment.execution_mode)?;
            super::shared_media::chunk(&execution, data, request)
        }
        Some("read_file") => {
            let environment: Environment = serde_json::from_value(request["environment"].clone())?;
            environment.check(policy)?;
            let args = &request["arguments"];
            let execution = super::shared_worktree::execution_root(root, request)?;
            check_data(&execution, relative_path(args, "path")?, &environment.execution_mode)?;
            Ok(ReadFile::open_registered(&execution, data)?.execute(args))
        }
        _ => Err(io::Error::other("Unknown workspace operation")),
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/shared_read.rs"]
mod tests;
