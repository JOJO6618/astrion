//! Git worktree operations confined to the registered remote share.
use crate::{
    project_git::{command::path_spelling, repository_root::validated_gitdir},
    worktree::{Target, Worktree},
};
use astrion_remote_device::identity::DeviceStore;
use serde_json::{Value, json};
use std::{
    io,
    path::{Path, PathBuf},
};

use super::shared_edit::{authorize, request_binding};

fn shared_checkout(root: &Path) -> io::Result<Worktree> {
    let root = path_spelling(root);
    if !validated_gitdir(&root, &root)
        .map_err(io::Error::other)?
        .is_some_and(|directory| directory.starts_with(&root))
    {
        return Err(io::Error::other("共享工作区需要有自己的 Git 仓库。"));
    }
    Worktree::new(&root).map_err(io::Error::other)
}

pub(crate) fn execution_root(root: &Path, request: &Value) -> io::Result<PathBuf> {
    match &request["worktree"] {
        Value::Null => Ok(root.to_owned()),
        Value::String(relative) => {
            shared_checkout(root)?.shared_tree(Path::new(relative)).map_err(io::Error::other)?;
            Ok(root.join(relative))
        }
        _ => Err(io::Error::other("无效的远程工作树绑定。")),
    }
}

pub(super) fn child_directory(root: &Path, request: &Value, create: bool) -> io::Result<PathBuf> {
    use crate::knowledge::storage::{ensure_dir, open_canonical_dir};
    use cap_fs_ext::DirExt;
    use std::path::Component;
    let base = execution_root(root, request)?;
    let raw = request["child_directory"].as_str().unwrap_or(".");
    let mode = request["environment"]["execution_mode"].as_str().unwrap_or_default();
    if raw == "." { return Ok(base); }
    let path = Path::new(raw);
    if path.as_os_str().is_empty() || path.components().any(|part| !matches!(part, Component::Normal(_))) {
        return Err(io::Error::other("子智能体工作目录必须位于目标工作树内。"));
    }
    let internal = path.strip_prefix(".astrion/sub_agent_work").ok().is_some_and(|name| {
        name.components().count() == 1 && name.to_str().is_some_and(|text| {
            text.strip_prefix("sub_").is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        })
    });
    if !internal && !super::shared_edit::editable_path(path) {
        return Err(io::Error::other("子智能体不能使用 Git 或 Astrion 内部目录。"));
    }
    super::shared_read::check_data(&base, raw, mode)?;
    let mut directory = open_canonical_dir(&base)?;
    for part in path.components() {
        directory = if create {
            let name = part.as_os_str().to_str().ok_or_else(|| io::Error::other("目录需要 UTF-8。"))?;
            ensure_dir(&directory, name)?
        } else { directory.open_dir_nofollow(part.as_os_str())? };
    }
    Ok(base.join(path))
}

pub(super) fn view(root: &Path, request: &Value) -> io::Result<Value> {
    let checkout = shared_checkout(root)?;
    let current = path_spelling(&execution_root(root, request)?);
    let root = path_spelling(root);
    let mut view = checkout.view(&json!({"git_worktree_enabled":true,"git_worktree":{"directory":current,"active":current != root}}))
        .map_err(io::Error::other)?;
    let mut trees = view["worktrees"].take().as_array().cloned().unwrap_or_default();
    trees.retain_mut(|entry| {
        let Some(path) = entry["directory"].as_str().map(Path::new).and_then(|path| path.strip_prefix(&root).ok()) else {
            return false;
        };
        if path.as_os_str().is_empty() {
            entry["directory"] = json!(".");
        } else {
            if checkout.shared_tree(path).is_err() { return false; }
            entry["directory"] = json!(path);
        }
        true
    });
    let relative = current.strip_prefix(&root).map_err(io::Error::other)?;
    view["directory"] = if relative.as_os_str().is_empty() { json!(".") } else { json!(relative) };
    view["worktrees"] = json!(trees);
    view["remote"] = json!(true);
    Ok(json!({"success":true,"data":view}))
}

pub(super) fn execute(
    root: &Path,
    store: &DeviceStore,
    share: &str,
    runner: bool,
    request: &Value,
) -> io::Result<Value> {
    let binding = request_binding(store, share, request)?;
    let proof = authorize(request, &binding)?;
    let prepare = || -> io::Result<Value> {
        let checkout = shared_checkout(root)?;
        let mut state = if proof.tool == "enter_worktree" {
            let target = serde_json::from_value::<Target>(request["arguments"]["target"].clone())?;
            let source = path_spelling(&execution_root(root, request)?);
            checkout
                .prepare_shared(target, &source)
                .map_err(io::Error::other)?
        } else {
            checkout.main_binding().map_err(io::Error::other)?
        };
        let relative = state
            .directory
            .strip_prefix(path_spelling(root))
            .map_err(io::Error::other)?;
        let selected = state
            .active
            .then(|| relative.to_str().map(str::to_owned))
            .map(|path| path.ok_or_else(|| io::Error::other("工作树路径需要 UTF-8。")))
            .transpose()?;
        state.directory = PathBuf::from(selected.as_deref().unwrap_or("."));
        Ok(json!({"success":true,"state":state,"worktree":selected}))
    };
    store.project_call(share, request, "", true, runner, |_| {
        Ok((
            prepare().unwrap_or_else(|error| json!({"success":false,"error":error.to_string()})),
            Value::Null,
        ))
    })
}
