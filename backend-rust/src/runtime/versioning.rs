//! Connect versioning mutations to the Runtime's Agent admission and storage lock.

use std::path::{Path as FilePath, PathBuf};

use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    routing::post,
};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::super::{Status, store::Task};
use super::{
    Reply, Runtime, RuntimeError, Store, error_reply, files, mutations, normalize_id,
    open_data_directory, python_bool, storage, transaction, verify_record_owner,
    verify_workspace_binding,
};
use crate::workspace_catalog::RegisteredWorkspace;

/// Browser-only mutation routes. The caller supplies CSRF and registered workspace scoping.
pub fn mutation_router(runtime: Runtime) -> Router {
    Router::new()
        .route("/api/conversations/{id}/versioning", post(toggle))
        .route("/api/conversations/{id}/versioning/restore", post(restore))
        .with_state(runtime)
}

async fn toggle(
    State(runtime): State<Runtime>,
    Extension(workspace): Extension<RegisteredWorkspace>,
    Path(id): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> Reply {
    mutate(
        runtime,
        workspace,
        id,
        payload,
        |store, workspace, id, body| {
            mutations::configure(store, workspace, id, python_bool(&body["enabled"]), None)
        },
    )
    .await
}

async fn restore(
    State(runtime): State<Runtime>,
    Extension(workspace): Extension<RegisteredWorkspace>,
    Path(id): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> Reply {
    let Ok(Json(body)) = payload else { return error_reply(RuntimeError::bad_request("Expected a JSON object")); };
    if !body.is_object() { return error_reply(RuntimeError::bad_request("Expected a JSON object")); }
    match tokio::task::spawn_blocking(move || super::actor_routes::restore(&runtime,&workspace,&id,&body)).await {
        Ok(Ok(data)) => (StatusCode::OK, Json(json!({"success": true, "data": data}))),
        Ok(Err(failure)) => {
            let (code,Json(mut result))=error_reply(failure.error);
            if let Some(report)=failure.report {result["report_path"]=json!(report.report_path);result["files"]=json!(report.files);}
            (code,Json(result))
        }
        Err(_) => error_reply(RuntimeError::storage("Versioning restore interrupted")),
    }
}

async fn mutate(
    runtime: Runtime,
    workspace: RegisteredWorkspace,
    id: String,
    payload: Result<Json<Value>, JsonRejection>,
    operation: impl FnOnce(&Store, &str, &str, &Value) -> Result<Value, RuntimeError> + Send + 'static,
) -> Reply {
    let Ok(Json(body)) = payload else {
        return error_reply(RuntimeError::bad_request("Expected a JSON object"));
    };
    if !body.is_object() {
        return error_reply(RuntimeError::bad_request("Expected a JSON object"));
    }
    let result = tokio::task::spawn_blocking(move || {
        let store = runtime.store()?;
        let id = normalize_id(&id);
        verify_workspace_binding(&store, &workspace.id, Some(&workspace.path))?;
        super::actor_routes::recover(&runtime,&store,&workspace.id,&id)?;
        require_idle(&store, &workspace.id, Some(&id))?;
        operation(&store, &workspace.id, &id, &body)
    })
    .await;
    match result {
        Ok(Ok(data)) => (StatusCode::OK, Json(json!({"success":true,"data":data}))),
        Ok(Err(error)) => error_reply(error),
        Err(_) => error_reply(RuntimeError::new(500, "Versioning mutation interrupted")),
    }
}

pub(in crate::runtime) fn set_enabled_on_create(
    store: &Store,
    workspace: &str,
    id: &str,
    initial_document: Option<&Value>,
) -> Result<(), RuntimeError> {
    if crate::web_assets::personalization::versioning_enabled_by_default(&store.data_dir)
        .map_err(storage)?
    {
        mutations::configure(store, workspace, id, true, initial_document)?;
    }
    Ok(())
}

type RecoveryAuthorization<'a> = dyn Fn(&str, Option<&str>, &FilePath, &str) -> Result<(), RuntimeError> + 'a;
type ChildCommitState<'a> = dyn Fn(&str, &str, &str) -> Result<bool, RuntimeError> + 'a;

/// Run before reading a session for Agent admission, while holding the Store lock.
#[cfg(test)]
pub(in crate::runtime) fn recover_pending(
    store: &Store,
    workspace: &str,
    id: &str,
) -> Result<(), RuntimeError> {
    recover_pending_inner(store, workspace, id, None)
}

/// The callbacks bind the recovered source and actor to their current permissions,
/// historical execution roots, and child archive while the Store lock is held.
pub(in crate::runtime) fn recover_pending_authorized(
    store: &Store,
    workspace: &str,
    id: &str,
    authorize: impl Fn(&str, Option<&str>, &FilePath, &str) -> Result<(), RuntimeError>,
    child_applied: impl Fn(&str, &str, &str) -> Result<bool, RuntimeError>,
) -> Result<(), RuntimeError> {
    recover_pending_inner(store, workspace, id, Some((&authorize, &child_applied)))
}

fn recover_pending_inner(
    store: &Store,
    workspace: &str,
    id: &str,
    checks: Option<(&RecoveryAuthorization<'_>, &ChildCommitState<'_>)>,
) -> Result<(), RuntimeError> {
    store.conversation_path(workspace, id)?;
    let data = open_data_directory(&store.data_dir).map_err(storage)?;
    let Some(records) = files::child(&data, "save", false).map_err(storage)? else {
        return Ok(());
    };
    if let Some(source) = transaction::pending_workspace(&records, workspace)? {
        if !recover_source(store, &data, &records, workspace, &source, checks)? {
            transaction::clear_workspace(&records, workspace)?;
        }
        if source == id {
            return Ok(());
        }
    }
    recover_source(store, &data, &records, workspace, id, checks).map(|_| ())
}

fn recover_source(
    store: &Store,
    data: &cap_std::fs::Dir,
    records: &cap_std::fs::Dir,
    workspace: &str,
    id: &str,
    checks: Option<(&RecoveryAuthorization<'_>, &ChildCommitState<'_>)>,
) -> Result<bool, RuntimeError> {
    store.conversation_path(workspace, id)?;
    let Some(marker) = files::child(records, id, false).map_err(storage)? else {
        return Ok(false);
    };
    if transaction::pending(&marker)?.is_none() {
        return Ok(false);
    }
    verify_record_owner(store, data, workspace, id)?;
    let _lock = files::lock(&marker).map_err(storage)?;
    let Some(journal) = transaction::pending(&marker)? else {
        return Ok(false);
    };
    require_idle(store, workspace, if journal.affects_workspace() { None } else { Some(id) })?;
    let (header, _) = store.header(workspace, id)?;
    verify_workspace_binding(store, workspace, None)?;
    let bound = &store.workspaces[workspace];
    super::super::goals::verify_conversation_root(bound, &header)?;
    let root = if checks.is_none() || journal.legacy_execution_root().is_some() {
        execution_root(store, workspace, &header)?
    } else {
        bound.clone()
    };
    if let Some((authorize, child_applied)) = checks {
        let actor = journal.actor_id().map(str::to_owned);
        transaction::recover_authorized(
            store, &marker, records, workspace, id, &root, journal,
            |root, path| authorize(id, actor.as_deref(), root, path),
            |actor, token| child_applied(id, actor, token),
        )?;
    } else {
        transaction::recover(store, &marker, records, workspace, id, &root, journal)?;
    }
    Ok(true)
}

pub(super) fn require_idle(
    store: &Store,
    workspace: &str,
    conversation: Option<&str>,
) -> Result<(), RuntimeError> {
    if store.tasks.values().any(|task| {
        task.workspace_id == workspace
            && task.status == Status::Running
            && conversation.is_none_or(|id| id == task.conversation_id)
    }) {
        return Err(RuntimeError::new(
            409,
            "A task is already running in this versioning scope",
        ));
    }
    Ok(())
}

pub(super) fn execution_root(
    store: &Store,
    workspace: &str,
    document: &Value,
) -> Result<PathBuf, RuntimeError> {
    verify_workspace_binding(store, workspace, None)?;
    let bound = &store.workspaces[workspace];
    super::super::goals::verify_conversation_root(bound, document)?;
    Ok(
        Runtime::worktree_execution_root(store, workspace, &document["metadata"])?
            .unwrap_or_else(|| bound.clone()),
    )
}

/// Capture the pre-admission message prefix before any work from this input can run.
pub(in crate::runtime) fn record_start(
    store: &Store,
    task: &Task,
    before: &Value,
    prior_count: usize,
) -> Result<Option<String>, RuntimeError> {
    if !eligible(task) {
        return inherit_anchor(store, task);
    }
    let anchor = task.version_message_id.as_deref()
        .ok_or_else(|| RuntimeError::storage("Checkpoint input has no message ID"))?;
    record_input(store, task, before, prior_count, anchor, &task.start.message)
}

pub(in crate::runtime) fn inherit_anchor(store: &Store, task: &Task) -> Result<Option<String>, RuntimeError> {
    let (header, _) = store.header(&task.workspace_id, &task.conversation_id)?;
    if !python_bool(&header["metadata"]["versioning"]["enabled"]) {
        return Ok(None);
    }
    mutations::latest_before_anchor(store, task)
}

pub(in crate::runtime) fn record_input(
    store: &Store,
    task: &Task,
    before: &Value,
    prior_count: usize,
    anchor: &str,
    message: &str,
) -> Result<Option<String>, RuntimeError> {
    let (header, _) = store.header(&task.workspace_id, &task.conversation_id)?;
    if !python_bool(&header["metadata"]["versioning"]["enabled"]) {
        return Ok(None);
    }
    let root = task_root(store, task)?;
    mutations::checkpoint(store, task, &header, before, root, prior_count, anchor, message)?;
    Ok(Some(anchor.to_owned()))
}

/// Update status without changing the prefix or the root captured during admission.
pub(in crate::runtime) fn record_finished(
    store: &Store,
    task_id: &str,
) -> Result<(), RuntimeError> {
    let task = store.tasks.get(task_id).ok_or_else(RuntimeError::task_not_found)?;
    let run_status = match task.status {
        Status::Succeeded => "completed",
        Status::Failed => "failed",
        Status::Stopped => "stopped",
        Status::Running => return Err(RuntimeError::new(409, "Versioning requires a finished task")),
    };
    if task.actor_anchor.is_none() && task.version_message_id.is_none() {
        return Ok(());
    }
    mutations::finish_checkpoint(store, task, run_status)
}

fn task_root<'a>(store: &'a Store, task: &'a Task) -> Result<&'a FilePath, RuntimeError> {
    verify_workspace_binding(store, &task.workspace_id, None)?;
    Ok(task
        .execution_root
        .as_deref()
        .unwrap_or(&store.workspaces[&task.workspace_id]))
}

pub(super) fn eligible(task: &Task) -> bool {
    !task.start.message.trim().is_empty()
        && !matches!(
            task.start.message_source.as_deref(),
            Some("git_review" | "workflow" | "schedule" | "goal_recovery" | "goal_review" | "goal_prompt"
                | "background_command" | "sub_agent")
        )
}

pub(super) fn timestamp() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .expect("current UTC timestamp is representable")
}
