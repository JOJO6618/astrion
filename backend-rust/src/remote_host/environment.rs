use super::{ApiError, RemoteHost, failure, storage};
use crate::web_auth::BrowserSession;
use astrion_remote_device::{
    ExecutionPolicy,
    session::{Binding, Environment},
};
use axum::{
    Extension, Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;

type Location = (String, String);

fn conflict() -> ApiError {
    failure(StatusCode::CONFLICT, "Remote workspace binding changed")
}

fn root(host: &RemoteHost, browser: &BrowserSession, workspace: &str) -> Result<PathBuf, ApiError> {
    let catalog = host.0.registry.load().map_err(storage)?;
    let selected = browser
        .selected_workspace_id()
        .or(catalog.default_workspace_id.clone());
    if selected.as_deref() != Some(workspace) {
        return Err(conflict());
    }
    catalog
        .by_id(workspace)
        .map(|ws| ws.path.clone())
        .ok_or_else(conflict)
}

async fn current_policy(
    host: &RemoteHost,
    browser: &BrowserSession,
    location: &Location,
    binding: &Binding,
) -> Result<ExecutionPolicy, ApiError> {
    let (workspace, conversation) = location;
    let path = root(host, browser, workspace)?;
    let link = host
        .check_binding(workspace, &path, conversation, binding)
        .map_err(storage)?;
    let result = link
        .read_workspace(
            &binding.target,
            &binding.public_key,
            &json!({"operation":"workspace_policy","activation":binding.activation}),
        )
        .await
        .map_err(storage)?;
    let current_root = root(host, browser, workspace)?;
    host.check_binding(workspace, &current_root, conversation, binding)
        .map_err(|_| conflict())?;
    if result["success"] != true {
        return Err(failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "Remote policy unavailable",
        ));
    }
    serde_json::from_value(result["policy"].clone())
        .map_err(|e| failure(StatusCode::BAD_GATEWAY, e))
}

fn snapshot(binding: &Binding, policy: Option<ExecutionPolicy>) -> Json<Value> {
    Json(
        json!({"binding":{"id":binding.id,"device":binding.target.device_name,"workspace":binding.target.name,"environment":binding.environment,"policy":policy}}),
    )
}

#[derive(Deserialize)]
pub(super) struct PolicyQuery {
    binding_id: Option<String>,
}

pub(super) async fn get(
    State(host): State<RemoteHost>,
    Extension(browser): Extension<BrowserSession>,
    Extension(runtime): Extension<crate::runtime::Runtime>,
    Path(location): Path<Location>,
    Query(query): Query<PolicyQuery>,
) -> Result<Json<Value>, ApiError> {
    root(&host, &browser, &location.0)?;
    runtime
        .web_metadata(&location.0, &location.1)
        .map_err(|_| failure(StatusCode::NOT_FOUND, "Conversation unavailable"))?;
    let Some(binding) = host.binding(&location.0, &location.1).map_err(storage)? else {
        return Ok(Json(json!({"binding":null})));
    };
    let Some(id) = query.binding_id else {
        return Ok(snapshot(&binding, None));
    };
    if id != binding.id {
        return Err(conflict());
    }
    let policy = current_policy(&host, &browser, &location, &binding).await?;
    Ok(snapshot(&binding, Some(policy)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    binding_id: String,
    expected: Environment,
    environment: Environment,
}

pub(super) async fn update(
    State(host): State<RemoteHost>,
    Extension(browser): Extension<BrowserSession>,
    Extension(runtime): Extension<crate::runtime::Runtime>,
    Path(location): Path<Location>,
    Json(form): Json<Update>,
) -> Result<Json<Value>, ApiError> {
    root(&host, &browser, &location.0)?;
    runtime
        .web_metadata(&location.0, &location.1)
        .map_err(|_| failure(StatusCode::NOT_FOUND, "Conversation unavailable"))?;
    let binding = host
        .binding(&location.0, &location.1)
        .map_err(storage)?
        .ok_or_else(conflict)?;
    if form.binding_id != binding.id || form.expected != binding.environment {
        return Err(conflict());
    }
    let policy = current_policy(&host, &browser, &location, &binding).await?;
    form.environment.check(policy).map_err(|e| {
        failure(
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            },
            e,
        )
    })?;
    let metadata = runtime
        .web_metadata(&location.0, &location.1)
        .map_err(|_| conflict())?;
    let data = host.0.directory.parent().ok_or_else(conflict)?;
    if form.environment.execution_mode == "direct"
        && crate::web_status::effective_modes(data, &metadata)
            .contains(&("permission_mode", "readonly"))
    {
        return Err(failure(
            StatusCode::FORBIDDEN,
            "Read-only conversations require a sandbox",
        ));
    }
    let updated = host
        .store()
        .map_err(storage)?
        .replace_environment(&location.0, &location.1, &binding, form.environment, policy)
        .map_err(storage)?
        .ok_or_else(conflict)?;
    Ok(snapshot(&updated, Some(policy)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Disconnect {
    binding_id: String,
}

pub(super) async fn disconnect(
    State(host): State<RemoteHost>,
    Extension(browser): Extension<BrowserSession>,
    Extension(runtime): Extension<crate::runtime::Runtime>,
    Path(location): Path<Location>,
    Json(form): Json<Disconnect>,
) -> Result<Json<Value>, ApiError> {
    let (workspace, conversation) = location;
    let root = root(&host, &browser, &workspace)?;
    runtime
        .web_metadata(&workspace, &conversation)
        .map_err(|_| failure(StatusCode::NOT_FOUND, "Conversation unavailable"))?;
    if !host
        .manual_disconnect(&workspace, &root, &conversation, &form.binding_id)
        .map_err(storage)?
    {
        return Err(conflict());
    }
    runtime
        .publish_remote_disconnects(&workspace, &conversation)
        .map_err(|e| failure(StatusCode::SERVICE_UNAVAILABLE, e.message))?;
    Ok(Json(json!({"success":true})))
}
