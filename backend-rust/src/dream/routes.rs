use axum::{Json, Router, extract::{State, rejection::JsonRejection}, http::StatusCode, routing::get};
use serde_json::{Value, json};
use super::Dream;

type Reply = (StatusCode, Json<Value>);

pub(super) fn router(dream: Dream) -> Router {
    Router::new().route("/api/dream", get(snapshot).patch(configure)).with_state(dream)
}

async fn snapshot(State(dream): State<Dream>) -> Reply {
    reply(tokio::task::spawn_blocking(move || dream.snapshot()).await.map_err(|e| e.to_string()).and_then(|r| r), StatusCode::SERVICE_UNAVAILABLE)
}

async fn configure(State(dream): State<Dream>, body: Result<Json<Value>, JsonRejection>) -> Reply {
    let Ok(Json(patch)) = body else { return (StatusCode::BAD_REQUEST, Json(json!({"success":false,"error":"Expected a JSON object"}))) };
    reply(tokio::task::spawn_blocking(move || dream.configure(&patch)).await.map_err(|e| e.to_string()).and_then(|r| r), StatusCode::BAD_REQUEST)
}

fn reply(result: Result<Value, String>, failure: StatusCode) -> Reply {
    match result { Ok(value) => (StatusCode::OK, Json(value)), Err(error) => (failure, Json(json!({"success":false,"error":error}))) }
}
