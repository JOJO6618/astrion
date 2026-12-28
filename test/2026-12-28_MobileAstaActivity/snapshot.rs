use super::{Asta, Runtime, activity::Tracker, tests::Fixture};
use crate::runtime::store::{Task, TaskStart};
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use serde_json::{Value, json};
use tower::ServiceExt;

async fn snapshot(service: &Asta) -> Value {
    let request = Request::get("/api/asta").body(Body::empty()).unwrap();
    let response = service.router().oneshot(request).await.unwrap();
    assert!(response.status().is_success());
    serde_json::from_slice(&to_bytes(response.into_body(), 1 << 20).await.unwrap()).unwrap()
}

#[tokio::test]
async fn asta_poll_keeps_short_tool_until_reply_without_changing_live_activity() {
    let fixture = Fixture::new();
    let runtime = Runtime::open(&fixture.data).unwrap();
    let service = fixture.service(runtime.clone());
    service.ensure_workspace().unwrap();
    let state = service.state().unwrap().clone();
    let (saved, _) = tokio::sync::oneshot::channel();
    let mut task = Task::new(
        TaskStart {
            id: "task".into(),
            created_at: 1.0,
            message: "test".into(),
            model_key: None,
            message_source: None,
        },
        &state.workspace_id,
        state.conversation_id,
        saved,
    );
    task.asta = true;
    task.asta_activity = Some(Tracker::new(service.0.activity.clone()));
    runtime.store().unwrap().tasks.insert("task".into(), task);
    let emit = |kind, data| runtime.record_asta_activity("task", kind, &data).unwrap();
    emit(
        "tool_start",
        json!({"id":"first","name":"read_file","arguments":{"intent":"Read notes"}}),
    );
    emit("asta_tool_end", json!({"id":"first"}));
    emit("api_request_start", json!({}));
    let waiting = snapshot(&service).await;
    assert_eq!(waiting["activity"]["state"], "wait");
    assert_eq!(waiting["activity_hint"]["intent"], "Read notes");
    emit("asta_message", json!({"status":"streaming","id":"reply"}));
    emit("api_request_start", json!({}));
    let replied = snapshot(&service).await;
    assert_eq!(replied["activity_after"], "reply");
    assert!(replied["activity_hint"].is_null());
    emit(
        "tool_start",
        json!({"id":"next","name":"read_file","arguments":{"intent":"Next"}}),
    );
    emit("asta_tool_end", json!({"id":"next"}));
    assert_eq!(snapshot(&service).await["activity_hint"]["intent"], "Next");
    emit("asta_message", json!({"status":"sent","id":"second"}));
    assert!(snapshot(&service).await["activity_hint"].is_null());
    runtime.store().unwrap().tasks.remove("task");
    assert!(snapshot(&service).await["activity_after"].is_null());
}
