use super::{
    Records, Runtime, RuntimeError, Store, actor, actor_restore, files, integration, mutations,
    normalize_id, open_data_directory, storage,
    transaction::{self, RestoreError, Transaction},
};
use crate::{sub_agents::Parent, workspace_catalog::RegisteredWorkspace};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashSet};

fn parent(store: &Store, workspace: &str, id: &str) -> Result<Parent, RuntimeError> {
    Ok(Parent {
        workspace_id: workspace.into(),
        root: store
            .workspaces
            .get(workspace)
            .ok_or_else(RuntimeError::session_not_found)?
            .clone(),
        conversation_id: id.into(),
    })
}

fn processes_idle(store: &Store, workspace: &str, id: &str) -> bool {
    integration::require_idle(store, workspace, Some(id)).is_ok()
        && !store.process_resources.versioning_busy(workspace, id)
}

pub(in crate::runtime) fn recover(
    runtime: &Runtime,
    store: &Store,
    workspace: &str,
    id: &str,
) -> Result<(), RuntimeError> {
    let data = open_data_directory(&store.data_dir).map_err(storage)?;
    let Some(records) = files::child(&data, "save", false).map_err(storage)? else {
        return Ok(());
    };
    let other = transaction::pending_workspace(&records, workspace)?;
    let mut candidates = vec![id.to_owned()];
    if let Some(other) = other
        && other != id
    {
        candidates.push(other)
    }
    let mut leases = Vec::new();
    for source in &candidates {
        store.conversation_path(workspace, source)?;
        let Some(session) = files::child(&records, source, false).map_err(storage)? else {
            continue;
        };
        if transaction::pending(&session)?.is_none() {
            continue;
        }
        integration::require_idle(store, workspace, Some(source))?;
        if store
            .process_resources
            .versioning_processes_running(workspace, source)
        {
            return Err(RuntimeError::new(409, "工作进程仍在运行，恢复等待对话空闲"));
        }
        if let Some(children) = &runtime.sub_agents {
            leases.push(
                children
                    .reserve_versioning_recovery(&parent(store, workspace, source)?)
                    .map_err(|e| RuntimeError::new(409, e))?,
            );
        }
    }
    let locks = RefCell::new(std::collections::HashMap::new());
    integration::recover_pending_authorized(
        store,
        workspace,
        id,
        |source, actor, root, path| {
            actor_restore::authorize(
                store,
                workspace,
                source,
                actor.unwrap_or("main"),
                root,
                path,
            )?;
            let path = root.join(path);
            if !locks.borrow().contains_key(&path) {
                let lock = actor::path_lock(&records, &path).map_err(storage)?;
                locks.borrow_mut().insert(path, lock);
            }
            Ok(())
        },
        |source, actor, txid| {
            runtime
                .sub_agents
                .as_ref()
                .ok_or_else(|| RuntimeError::storage("Child archive unavailable"))?
                .child_restore_applied(&parent(store, workspace, source)?, actor, txid)
                .map_err(RuntimeError::storage)
        },
    )
}

pub(super) fn status(
    runtime: &Runtime,
    store: &Store,
    workspace: &RegisteredWorkspace,
    id: &str,
    records: &Records,
) -> Result<Value, RuntimeError> {
    let mut status = records.status()?;
    let parent = parent(store, &workspace.id, id)?;
    let mut actors = vec![json!({"id":"main","name":"main"})];
    let mut idle = processes_idle(store, &workspace.id, id);
    if let Some(children) = &runtime.sub_agents {
        actors.extend(
            children
                .list_actors(&parent)
                .map_err(RuntimeError::storage)?,
        );
        idle &= children
            .versioning_idle(&parent)
            .map_err(RuntimeError::storage)?;
    }
    status["actors"] = json!(actors);
    status["restore_available"] = json!(idle && records.enabled);
    status["supports_workspace_tracking"] = json!(true);
    Ok(status)
}

pub(super) fn rows(
    runtime: &Runtime,
    store: &Store,
    workspace: &RegisteredWorkspace,
    record: &Records,
    actor_id: &str,
    seq: Option<u64>,
) -> Result<Value, RuntimeError> {
    let mut rows = if actor_id == "main" {
        record.checkpoints().map_err(storage)?
    } else {
        runtime
            .sub_agents
            .as_ref()
            .ok_or_else(RuntimeError::session_not_found)?
            .list_child_checkpoints(&parent(store, &workspace.id, &record.id)?, actor_id)
            .map_err(|e| RuntimeError::new(404, e))?
    };
    if let Some(seq) = seq {
        rows.retain(|row| super::sequence(row) == seq)
    } else if !record.enabled {
        rows.clear()
    }
    let shallow = if actor_id == "main" && rows.iter().any(|r| r["actor_anchor"].is_null()) {
        record.shallow_history().map_err(storage)?
    } else {
        None
    };
    if let Some(dir) = &record.directory
        && rows.iter().any(|row| row["actor_anchor"].is_string())
    {
        let detail_workspace = seq.map(|_| {
            crate::project_git::canonicalize(&workspace.path)
                .unwrap_or_else(|_| workspace.path.clone())
        });
        super::actor_summary::decorate(dir, actor_id, &mut rows, detail_workspace.as_deref())
            .map_err(storage)?;
    }
    for row in rows
        .iter_mut()
        .filter(|row| !row["actor_anchor"].is_string())
    {
        record
            .decorate(row, shallow.as_ref(), seq.is_some())
            .map_err(storage)?;
    }
    if seq.is_some() {
        return rows.pop().ok_or_else(super::checkpoint_missing);
    }
    Ok(
        json!({"enabled":record.enabled,"mode":"overwrite","tracking_mode":record.tracking_mode,"items":rows}),
    )
}

pub(super) fn restore(
    runtime: &Runtime,
    workspace: &RegisteredWorkspace,
    raw_id: &str,
    body: &Value,
) -> Result<Value, RestoreError> {
    let id = normalize_id(raw_id);
    let store = runtime.store()?;
    super::verify_workspace_binding(&store, &workspace.id, Some(&workspace.path))?;
    recover(runtime, &store, &workspace.id, &id)?;
    if !processes_idle(&store, &workspace.id, &id) {
        return Err(RuntimeError::new(409, "对话仍有活动任务、运行中的命令或待处理的后台通知").into());
    }
    let parent = parent(&store, &workspace.id, &id)?;
    let _lease = runtime
        .sub_agents
        .as_ref()
        .map(|children| children.reserve_idle_versioning(&parent))
        .transpose()
        .map_err(|e| RuntimeError::new(409, e))?;
    let actor = match body.get("actor_id") {
        None => "main",
        Some(v) => v
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| RuntimeError::bad_request("Invalid versioning actor"))?,
    };
    if actor == "main" {
        return mutations::restore(&store, &workspace.id, &id, body);
    }
    if body["mode"]
        .as_str()
        .is_some_and(|mode| mode != "overwrite")
    {
        return Err(RuntimeError::bad_request("子智能体支持原地回溯").into());
    }
    let (header, _) = store.header(&workspace.id, &id)?;
    if !super::python_bool(&header["metadata"]["versioning"]["enabled"]) {
        return Err(RuntimeError::bad_request("Versioning is disabled").into());
    }
    let scope = body["tracking_mode"]
        .as_str()
        .unwrap_or(super::CONVERSATION_ONLY);
    if !matches!(
        scope,
        super::CONVERSATION_ONLY | super::WORKSPACE_AND_CONVERSATION
    ) {
        return Err(RuntimeError::bad_request("Invalid restore scope").into());
    }
    let seq = body["seq"]
        .as_u64()
        .ok_or_else(|| RuntimeError::bad_request("Invalid child checkpoint"))?;
    let children = runtime
        .sub_agents
        .as_ref()
        .ok_or_else(RuntimeError::session_not_found)?;
    let plan = children
        .prepare_child_restore(&parent, actor, seq)
        .map_err(|e| RuntimeError::new(409, e))?;
    let records = mutations::Directories::open(&store, &workspace.id, &id)?;
    let _lock = files::lock(&records.session).map_err(storage)?;
    let mut tx = Transaction::new_child(
        &records.session,
        &records.records,
        &workspace.id,
        &id,
        actor,
    )?;
    let with_files = scope == super::WORKSPACE_AND_CONVERSATION;
    if with_files {
        tx.enable_report(&parent.root).map_err(storage)?;
    }
    let anchors: HashSet<_> = plan.anchors.iter().cloned().collect();
    actor_restore::stage(
        &store,
        &records.session,
        &mut tx,
        &workspace.id,
        &id,
        &id,
        actor,
        &anchors,
        with_files,
    )?;
    let report = tx.commit_child(
        &store,
        |token| {
            children
                .restore_child_context(&parent, &plan, token)
                .map_err(RuntimeError::storage)
        },
        |actor, token| {
            children
                .child_restore_applied(&parent, actor, token)
                .map_err(RuntimeError::storage)
        },
    )?;
    Ok(
        json!({"restore_mode":"overwrite","conversation_id":id,"actor_id":actor,"restored_seq":seq,"tracking_mode":scope,"files":report.files,"report_path":report.report_path}),
    )
}
