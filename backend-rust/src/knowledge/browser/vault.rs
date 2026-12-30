//! The HTTP API has no password read or fill operation. A website cannot
//! nominate an owner, a Unix socket, or a browser operation through this API.
use super::*;
use crate::runtime::native_browser::BrowserBridge;
use std::time::Duration;

pub(super) async fn load(
    State(state): State<BrowserPreferences>,
    Extension(session): Extension<BrowserSession>,
    headers: HeaderMap,
    Query(scope): Query<ScopeQuery>,
) -> Response {
    dispatch(state, session, headers, scope, None).await
}

pub(super) async fn change(
    State(state): State<BrowserPreferences>,
    Extension(session): Extension<BrowserSession>,
    headers: HeaderMap,
    Query(scope): Query<ScopeQuery>,
    Json(body): Json<Value>,
) -> Response {
    dispatch(state, session, headers, scope, Some(body)).await
}

fn scoped_identity(
    state: &BrowserPreferences,
    session: &BrowserSession,
    headers: &HeaderMap,
    scope: &ScopeQuery,
    body: &Value,
) -> Result<Value, BrowserError> {
    let workspace = state.0.workspaces.resolve(session, headers, scope, body)?;
    let raw = body["conversation_id"]
        .as_str()
        .or(scope.conversation_id.as_deref())
        .ok_or(BrowserError::UncreatedConversation)?;
    let id = conversation(raw).ok_or(BrowserError::NotFound)?;
    let mode = state.0.runtime.mode(&workspace, &id)?;
    if !mode.enabled || mode.pending == Some(BrowserPending::Off) {
        return Err(BrowserError::Unsupported);
    }
    Ok(json!({"username":"host", "workspace_id":workspace, "conversation_id":id}))
}

async fn dispatch(
    state: BrowserPreferences,
    session: BrowserSession,
    headers: HeaderMap,
    scope: ScopeQuery,
    input: Option<Value>,
) -> Response {
    let linux = cfg!(target_os = "linux");
    let browser = state
        .0
        .runtime
        .host_runtime()
        .and_then(Runtime::desktop_browser_bridge);
    let Some(BrowserBridge::Linux(bridge)) = browser else {
        return if input.is_none() {
            Json(json!({"success":true,"linux":linux,"available":false,"vaultAvailable":false,"prompt":null})).into_response()
        } else {
            BrowserError::Unsupported.response()
        };
    };
    let read = input.is_none();
    let body = input.unwrap_or(Value::Null);
    let action = if read {
        if scope.conversation_id.is_some() {
            "prompt"
        } else {
            "list"
        }
    } else {
        body["action"].as_str().unwrap_or_default()
    };
    let (operation, payload) = match action {
        "prompt" | "accept" | "dismiss" if read == (action == "prompt") => {
            let identity = match scoped_identity(&state, &session, &headers, &scope, &body) {
                Ok(identity) => identity,
                Err(BrowserError::Unsupported) if read => {
                    return Json(
                        json!({"success":true,"linux":true,"available":true,"prompt":null}),
                    )
                    .into_response();
                }
                Err(e) => return e.response(),
            };
            (action, json!({"identity":identity,"id":body["id"]}))
        }
        "list" if read => ("vault", json!({"action":"list"})),
        "save" | "remove" | "settings" if !read => {
            let mut request = json!({"action":action});
            for key in [
                "origin",
                "id",
                "username",
                "password",
                "expectedUpdatedAt",
                "settings",
            ] {
                if let Some(value) = body.get(key) {
                    request[key] = value.clone();
                }
            }
            ("vault", request)
        }
        _ => return BrowserError::InvalidRequest("无效的密码管理操作。").response(),
    };
    let result = bridge
        .post(operation, &payload, Duration::from_secs(8))
        .await;
    let mut answer = match result {
        Ok(value) => value,
        Err(_) if read => json!({"success":true,"vaultAvailable":false,"prompt":null}),
        Err(_) => return BrowserError::Unavailable.response(),
    };
    answer["linux"] = json!(true);
    answer["available"] = json!(true);
    ([("cache-control", "no-store")], Json(answer)).into_response()
}
