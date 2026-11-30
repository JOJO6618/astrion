//! Reconstruct the inverse of an actor's own edits in reverse order before modifying disk.
use super::{
    RuntimeError, Store,
    actor::{self, Edit},
    diff, files, integration, open_data_directory, storage,
    transaction::{self, FileState, RestoreError, RestoreFile, Transaction},
};
use crate::{runtime::host_policy, sub_agents::Parent, worktree::Worktree};
use cap_std::fs::Dir;
use std::{
    collections::{BTreeMap, HashSet},
    io,
    path::{Path, PathBuf},
};

pub(super) fn authorize(
    store: &Store,
    workspace: &str,
    id: &str,
    actor: &str,
    root: &Path,
    path: &str,
) -> Result<(), RuntimeError> {
    let base = store
        .workspaces
        .get(workspace)
        .ok_or_else(RuntimeError::session_not_found)?;
    let denied = || {
        RuntimeError::new(
            403,
            "Historical destination is no longer authorized for this actor",
        )
    };
    transaction::validate_path(path, true).map_err(storage)?;
    let dest = root.join(path);
    let reader =
        crate::tools::read_file::ReadFile::open(root, &store.data_dir).map_err(|_| denied())?;
    let absolute = dest.to_str().ok_or_else(denied)?;
    if reader.checked_relative_path(absolute).ok().as_deref() != Some(Path::new(path)) {
        return Err(denied());
    }
    if let Some(deploy) = store.process_resources.deployment()
        && host_policy::forbidden_path(&dest, &host_policy::load_paths(deploy)?)?
    {
        return Err(denied());
    }
    let direct = if actor == "main" {
        let (header, _) = store.header(workspace, id)?;
        let modes = crate::web_status::effective_modes(&store.data_dir, &header["metadata"]);
        if modes.contains(&("permission_mode", "readonly")) {
            return Err(denied());
        }
        if !root.starts_with(base)
            && integration::execution_root(store, workspace, &header)
                .ok()
                .as_deref()
                == Some(root)
        {
            // A registered main worktree also carries the active conversation's temporary grant.
            return Ok(());
        }
        modes.contains(&("execution_mode", "direct"))
    } else {
        let parent = Parent {
            workspace_id: workspace.into(),
            root: base.clone(),
            conversation_id: id.into(),
        };
        let (_, access, working) =
            crate::sub_agents::versioning_child_scope(&store.data_dir, &parent, actor)
                .map_err(RuntimeError::storage)?;
        if access == "working_dir_write" && !dest.starts_with(&working) {
            return Err(denied());
        }
        if !root.starts_with(base) && !matches!(access.as_str(), "full_access" | "workspace_write")
        {
            return Err(denied());
        }
        access == "full_access"
    };
    if root.starts_with(base) {
        if let Ok(relative) = root.strip_prefix(base.join(".astrion/worktrees")) {
            let tree = relative.iter().next().ok_or_else(denied)?;
            Worktree::new(base)
                .and_then(|repo| repo.inspect(&base.join(".astrion/worktrees").join(tree)))
                .map_err(|_| denied())?;
        } else if root.starts_with(base.join(".astrion"))
            && !(actor != "main" && root.starts_with(base.join(".astrion/sub_agent_work")))
        {
            return Err(denied());
        }
        return Ok(());
    }
    Worktree::new(base)
        .and_then(|repo| repo.inspect(root))
        .map_err(|_| denied())?;
    if host_policy::scheduled_worktree_authorized(store, base, root, direct)? {
        Ok(())
    } else {
        Err(denied())
    }
}

fn inverse(current: Option<FileState>, edit: &Edit, dir: &Dir) -> io::Result<Option<FileState>> {
    let after = actor::load(dir, &edit.after)?;
    let before = actor::load(dir, &edit.before)?;
    if current == after {
        return Ok(before);
    }
    let conflict = || io::Error::other("同一文件的后续修改与本次撤回冲突");
    let (Some(current), Some(after), Some(before)) = (current, after, before) else {
        return Err(conflict());
    };
    let mode = if after.mode == current.mode {
        before.mode
    } else if after.mode == before.mode {
        current.mode
    } else {
        return Err(conflict());
    };
    let bytes = if current.bytes == after.bytes {
        before.bytes
    } else if before.bytes == after.bytes {
        current.bytes
    } else {
        fn text(bytes: &[u8]) -> Option<&str> {
            if bytes.contains(&0) {
                None
            } else {
                std::str::from_utf8(bytes).ok()
            }
        }
        diff::merge_independent(
            text(&after.bytes).ok_or_else(conflict)?,
            text(&before.bytes).ok_or_else(conflict)?,
            text(&current.bytes).ok_or_else(conflict)?,
        )
        .ok_or_else(conflict)?
        .into_bytes()
    };
    Ok(Some(FileState::workspace(bytes, mode)))
}

fn preflight_error(
    store: &Store,
    workspace: &str,
    id: &str,
    files: Vec<RestoreFile>,
) -> RestoreError {
    match transaction::write_preflight_report(&store.workspaces[workspace], id, files) {
        Ok(report) => RestoreError {
            error: RuntimeError::new(409, "撤回预检失败，尚未写入文件"),
            report: Some(report),
        },
        Err(error) => storage(error).into(),
    }
}

/// Legacy checkpoints have no authorship for their snapshots. Never let a legacy
/// write cover a modern actor's history on a shared checkout.
pub(super) fn guard_legacy(
    store: &Store,
    session: &Dir,
    workspace: &str,
    id: &str,
    root: &Path,
    paths: &HashSet<String>,
    tx: &mut Transaction<'_>,
) -> Result<(), RestoreError> {
    let mut protected = HashSet::new();
    if let Some(actors) = files::child(session, "actors", false).map_err(storage)? {
        for entry in actors.entries().map_err(storage)? {
            let name = entry.map_err(storage)?.file_name();
            let dir = actor::actor_dir(
                session,
                name.to_str()
                    .ok_or_else(|| RuntimeError::storage("Invalid actor directory"))?,
                false,
            )
            .map_err(storage)?
            .ok_or_else(|| RuntimeError::storage("Missing actor archive"))?;
            let history = actor::history(&dir).map_err(storage)?;
            for edit in history
                .edits
                .iter()
                .chain(history.pending.values().flatten())
            {
                protected.insert(actor::path_lock_key(&edit.root.join(&edit.path)));
            }
        }
    }
    let records = mutations_records(store)?;
    let mut report = Vec::new();
    let mut failed = false;
    let mut paths: Vec<_> = paths.iter().collect();
    paths.sort();
    for path in paths {
        let absolute = root.join(path);
        let checked = (|| -> io::Result<()> {
            authorize(store, workspace, id, "main", root, path).map_err(io::Error::other)?;
            if protected.contains(&actor::path_lock_key(&absolute)) {
                return Err(io::Error::other(
                    "旧快照缺少写入者信息，该文件已有逐智能体记录",
                ));
            }
            tx.hold_path_lock(actor::path_lock(&records, &absolute)?);
            Ok(())
        })();
        let reason = checked.err().map(|error| error.to_string());
        failed |= reason.is_some();
        report.push(RestoreFile {
            root: root.to_owned(),
            path: path.clone(),
            status: if reason.is_some() {
                "conflict"
            } else {
                "pending"
            }
            .into(),
            reason,
        });
    }
    if failed {
        Err(preflight_error(store, workspace, id, report))
    } else {
        Ok(())
    }
}

pub(super) fn stage(
    store: &Store,
    session: &Dir,
    tx: &mut Transaction<'_>,
    workspace: &str,
    id: &str,
    target_id: &str,
    actor_id: &str,
    anchors: &HashSet<String>,
    with_files: bool,
) -> Result<(), RestoreError> {
    let Some(dir) = actor::actor_dir(session, actor_id, false).map_err(storage)? else {
        return Ok(());
    };
    let mut history = actor::history(&dir).map_err(storage)?;
    let mut report = Vec::new();
    for edit in history.pending.values().flatten() {
        if anchors.contains(&edit.anchor) {
            report.push(RestoreFile {
                root: edit.root.clone(),
                path: edit.path.clone(),
                status: "pending".into(),
                reason: Some("文件写入尚未结算，改前版本已保留".into()),
            });
        }
    }
    if !history.pending.is_empty() && target_id != id || !report.is_empty() && !with_files {
        return Err(RuntimeError::new(409, "尚有未结算的文件记录，无法裁剪或复制").into());
    }
    if !report.is_empty() {
        return Err(preflight_error(store, workspace, id, report));
    }
    if with_files {
        let mut groups: BTreeMap<PathBuf, Vec<&Edit>> = BTreeMap::new();
        for edit in history
            .edits
            .iter()
            .rev()
            .filter(|e| anchors.contains(&e.anchor))
        {
            groups
                .entry(edit.root.join(&edit.path))
                .or_default()
                .push(edit);
        }
        let records = mutations_records(store)?;
        let mut failed = false;
        for edits in groups.values() {
            let first = edits[0];
            let planned = (|| -> io::Result<()> {
                for edit in edits {
                    authorize(store, workspace, id, actor_id, &edit.root, &edit.path)
                        .map_err(io::Error::other)?;
                }
                tx.hold_path_lock(actor::path_lock(&records, &first.root.join(&first.path))?);
                let checkout = first
                    .checkout
                    .as_ref()
                    .ok_or_else(|| io::Error::other("历史编辑缺少采集时的 Git 工作树身份"))?;
                for edit in edits {
                    if actor::directory_id(&open_data_directory(&edit.root)?)? != edit.identity {
                        return Err(io::Error::other("历史执行目录已被替换"));
                    }
                    if edit.checkout.as_ref() != Some(checkout) {
                        return Err(io::Error::other(
                            "同一文件的历史编辑来自不同的 Git 工作树或分支",
                        ));
                    }
                    checkout.check(&edit.root, &edit.path)?;
                }
                let expected =
                    transaction::capture(&open_data_directory(&first.root)?, &first.path, true)?;
                let mut target = expected.clone();
                for edit in edits {
                    target = inverse(target, edit, &dir)?;
                }
                tx.change_checked_checkout(&first.root, &first.path, expected, target, checkout)
            })();
            let (status, reason) = match planned {
                Ok(()) => ("pending", None),
                Err(error) => {
                    failed = true;
                    ("conflict", Some(error.to_string()))
                }
            };
            report.push(RestoreFile {
                root: first.root.clone(),
                path: first.path.clone(),
                status: status.into(),
                reason,
            });
        }
        if failed {
            return Err(preflight_error(store, workspace, id, report));
        }
    }
    history.edits.retain(|edit| !anchors.contains(&edit.anchor));
    let target = format!("{target_id}/actors/{actor_id}");
    if target_id != id {
        let mut copied = HashSet::new();
        for version in history
            .edits
            .iter()
            .flat_map(|e| [&e.before, &e.after])
            .filter_map(Option::as_ref)
        {
            if copied.insert(&version.digest) {
                let state = actor::load(&dir, &Some(version.clone()))
                    .map_err(storage)?
                    .expect("present version");
                tx.put(
                    &format!("{target}/contents/{}", version.digest),
                    state.bytes,
                )
                .map_err(storage)?;
            }
        }
    }
    tx.put(
        &format!("{target}/{}", actor::MANIFEST),
        serde_json::to_vec(&history).map_err(RuntimeError::storage)?,
    )
    .map_err(storage)?;
    Ok(())
}

fn mutations_records(store: &Store) -> Result<Dir, RestoreError> {
    files::child(
        &open_data_directory(&store.data_dir).map_err(storage)?,
        "save",
        false,
    )
    .map_err(storage)?
    .ok_or_else(|| RuntimeError::storage("Missing version archive").into())
}
