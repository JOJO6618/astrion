//! Read the Git state of a workspace or its conversation-bound checkout.

mod git_dir;

use std::{collections::HashMap, path::Path};

use axum::{
    Extension, Json, Router,
    extract::{RawQuery, State},
    http::StatusCode,
    routing::get,
};
use serde_json::{Value, json};

use crate::{runtime::Runtime, workspace_catalog::RegisteredWorkspace};

use super::view::{Checkout, checkout_data, name};
use super::{Reply, canonicalize, error};

const BINDING_UNAVAILABLE: &str = "工作树执行目录已失效，请先返回主目录或选择有效工作树。";
const BINDING_UNAUTHORIZED: &str =
    "工作树执行目录位于工作区外且未记录授权，请先返回主目录或选择有效工作树。";
const GIT_UNAVAILABLE: &str = "工作树 Git 记录已失效，请返回主目录或选择有效工作树。";
const CONVERSATION_MISSING: &str = "找不到当前工作区中的对话。";

/// Mount under browser authentication and a scope that resolves the trusted
/// `RegisteredWorkspace`. An empty catalog is handled by this router.
pub fn workspace_router(runtime: Runtime) -> Router {
    Router::new()
        .route("/api/project/git-summary", get(summary))
        .route("/api/project/git-diff", get(diff))
        .with_state(runtime)
}

async fn summary(
    State(runtime): State<Runtime>,
    workspace: Option<Extension<RegisteredWorkspace>>,
    RawQuery(query): RawQuery,
) -> Reply {
    respond(runtime, workspace, query, false).await
}

async fn diff(
    State(runtime): State<Runtime>,
    workspace: Option<Extension<RegisteredWorkspace>>,
    RawQuery(query): RawQuery,
) -> Reply {
    respond(runtime, workspace, query, true).await
}

async fn respond(
    runtime: Runtime,
    workspace: Option<Extension<RegisteredWorkspace>>,
    query: Option<String>,
    diff: bool,
) -> Reply {
    let Some(Extension(workspace)) = workspace else {
        return (
            StatusCode::OK,
            Json(json!({
                "success": false, "code": "no_workspace", "error": "No workspace is selected",
            })),
        );
    };
    let params = parameters(query.as_deref());
    if let Some(conversation) = params.get("conversation_id").filter(|id| !id.is_empty()) {
        match runtime
            .remote_git_view(&workspace, conversation, diff, &params)
            .await
        {
            Ok(Some(data)) => return (StatusCode::OK, Json(json!({"success":true,"data":data}))),
            Err(e) => return error(StatusCode::SERVICE_UNAVAILABLE, &e.to_string()),
            Ok(None) => {}
        }
    }
    match tokio::task::spawn_blocking(move || read(&runtime, &workspace, query.as_deref(), diff))
        .await
    {
        Ok(Ok(data)) => (StatusCode::OK, Json(json!({"success": true, "data": data}))),
        Ok(Err(message)) => error(StatusCode::BAD_REQUEST, message),
        Err(_) => error(StatusCode::INTERNAL_SERVER_ERROR, "Git 查询被中断。"),
    }
}

fn parameters(query: Option<&str>) -> HashMap<String, String> {
    let mut params = HashMap::new();
    for (key, value) in
        serde_urlencoded::from_str::<Vec<(String, String)>>(query.unwrap_or_default())
            .unwrap_or_default()
    {
        // Flask's MultiDict uses the first value for a repeated parameter.
        params.entry(key).or_insert(value);
    }
    params
}

fn read(
    runtime: &Runtime,
    workspace: &RegisteredWorkspace,
    query: Option<&str>,
    diff: bool,
) -> Result<Value, &'static str> {
    let params = parameters(query);
    let metadata = match params.get("conversation_id").filter(|id| !id.is_empty()) {
        Some(id) => runtime
            .web_metadata(&workspace.id, id)
            .map_err(|_| CONVERSATION_MISSING)?,
        None => Value::Null,
    };
    let enabled = metadata["git_worktree_enabled"] == true;
    let binding = &metadata["git_worktree"];
    let workspace_root = canonicalize(&workspace.path).unwrap_or_else(|_| workspace.path.clone());
    let unavailable = |message| {
        enabled
            .then(|| unavailable_binding(&workspace_root, binding, message))
            .flatten()
    };
    let execution = match execution_root(&workspace_root, enabled, binding) {
        Ok(path) => path,
        Err(message) if !diff => return unavailable(message).ok_or(message),
        Err(message) => return Err(message),
    };
    let checkout = git_dir::mapped_git_dir(&workspace_root, execution)
        .ok()
        .and_then(|git_dir| {
            let bound = execution != workspace_root;
            if bound && git_dir.is_none() {
                crate::worktree::Worktree::new(&workspace_root)
                    .and_then(|tree| tree.inspect(execution))
                    .ok()?;
            }
            Checkout::open(execution, git_dir, bound)
        });
    let Some(checkout) = checkout else {
        return Ok(if diff {
            json!({"has_git": false, "files": []})
        } else {
            unavailable(GIT_UNAVAILABLE).unwrap_or_else(|| json!({"has_git": false}))
        });
    };
    Ok(checkout_data(
        &checkout,
        &workspace_root,
        enabled,
        binding,
        diff,
        &params,
    ))
}

fn execution_root<'a>(
    workspace: &'a Path,
    enabled: bool,
    binding: &'a Value,
) -> Result<&'a Path, &'static str> {
    if !enabled {
        return Ok(workspace);
    }
    let directory = match &binding["directory"] {
        Value::Null => workspace,
        Value::String(path) if path.is_empty() => workspace,
        Value::String(path) => Path::new(path),
        _ => return Err(BINDING_UNAVAILABLE),
    };
    if !directory.is_absolute()
        || !directory.is_dir()
        || !canonicalize(directory).is_ok_and(|path| path == directory)
    {
        return Err(BINDING_UNAVAILABLE);
    }
    if !directory.starts_with(workspace) {
        let granted = binding["grant"]["path"]
            .as_str()
            .map(str::trim)
            .filter(|path| !path.is_empty());
        if granted
            .and_then(|path| canonicalize(Path::new(path)).ok())
            .as_deref()
            != Some(directory)
        {
            return Err(BINDING_UNAUTHORIZED);
        }
    }
    Ok(directory)
}

fn unavailable_binding(workspace: &Path, binding: &Value, message: &str) -> Option<Value> {
    if binding["active"] != true {
        return None;
    }
    let branch = binding["branch"]
        .as_str()
        .filter(|branch| !branch.is_empty())
        .unwrap_or("HEAD");
    Some(json!({
        "has_git": true, "project_name": name(workspace), "project_path": binding["directory"],
        "branch": branch, "git_worktree_enabled": true, "git_worktree": binding, "binding_error": message,
    }))
}

#[cfg(test)]
#[path = "../../../test/2026-11-26_RustGit工作区概览/workspace_git_contract.rs"]
mod tests;
