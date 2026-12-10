use super::*;
use axum::{Json, routing::post};
use std::time::Duration;
use tokio::sync::Notify;

const MILESTONES: [u8; 11] = [5, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100];

#[tokio::test]
async fn asta_avatar_poke_milestones_reach_the_model_once_without_user_bubbles() {
    let fixture = Fixture::new();
    let runtime = Runtime::open(&fixture.data).unwrap();
    let service = fixture.service(runtime.clone());
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let handler = {
        let (requests, started, release) = (requests.clone(), started.clone(), release.clone());
        move |Json(body): Json<Value>| {
            let index = {
                let mut seen = requests.lock().unwrap();
                seen.push(body);
                seen.len()
            };
            let (started, release) = (started.clone(), release.clone());
            async move {
                if index == 1 {
                    started.notify_one();
                    release.notified().await;
                }
                let arguments = json!({"intent":"Reply","type":"text","text":"Fixture reaction","end_turn":true});
                let call = json!({"index":0,"id":format!("poke-reply-{index}"),"type":"function",
                    "function":{"name":"send_message_to_user","arguments":arguments.to_string()}});
                let part = json!({"choices":[{"index":0,"delta":{"tool_calls":[call]},"finish_reason":null}]});
                let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]});
                (
                    [("content-type", "text/event-stream")],
                    format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"),
                )
            }
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let app = service.router().route("/chat/completions", post(handler));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    state::save(&fixture.root.join("config/custom_models.json"),
        &json!({"models":[{"model_name":"fixture","model_id":"fixture","url":origin,"apikey":"synthetic"}]})).unwrap();
    service
        .configure(&json!({"enabled":true,"model":"fixture"}))
        .unwrap();
    service.state().unwrap().welcomed = true;
    let conversation = service.state().unwrap().conversation_id.clone();
    let streak = uuid::Uuid::new_v4();
    let client = reqwest::Client::new();
    let submit = |count, reset_at| {
        client.post(format!("{origin}/api/asta/avatar-poke")).json(&json!({
        "conversation_id":conversation,"context_reset_at":reset_at,"streak_id":streak,"count":count,
    })).send()
    };

    for count in [0, 4, 6, 15, 101, 110] {
        assert_eq!(submit(count, 0.0).await.unwrap().status().as_u16(), 400);
    }
    assert_eq!(submit(5, 123.0).await.unwrap().status().as_u16(), 400);
    for _ in 0..2 {
        assert!(submit(5, 0.0).await.unwrap().status().is_success());
    }
    service.flush().unwrap();
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    let initial_task = service.snapshot().unwrap()["task_id"].clone();
    let initial_wire = requests.lock().unwrap()[0]["messages"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(initial_wire.last().unwrap()["role"], "user");
    assert!(
        initial_wire.last().unwrap()["content"]
            .as_str()
            .unwrap()
            .contains("形象 5 次")
    );

    // Submit the rest while the task is busy, including more than fit in one guidance batch.
    for count in &MILESTONES[1..] {
        assert!(submit(*count, 0.0).await.unwrap().status().is_success());
    }
    service.flush().unwrap();
    assert_eq!(service.snapshot().unwrap()["task_id"], initial_task);
    release.notify_one();
    let expected: Vec<_> = MILESTONES
        .iter()
        .map(|count| format!("avatar-poke-{streak}-{count}"))
        .collect();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            service.flush().unwrap();
            let done = {
                let saved = service.state().unwrap();
                expected.iter().all(|id| saved.consumed.contains(id))
            };
            if done && service.snapshot().unwrap()["running"] == false {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let document = runtime
        .store()
        .unwrap()
        .read("asta", &conversation)
        .unwrap();
    let stored: Vec<_> = document.raw()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["metadata"]["source"] == "avatar_poke")
        .map(|row| {
            assert_eq!(row["role"], "user");
            assert_eq!(row["metadata"]["runtime_injected"], true);
            row["message_id"].as_str().unwrap()
        })
        .collect();
    assert_eq!(stored, expected);
    let recorded = requests.lock().unwrap();
    assert!(
        recorded[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["content"]
                .as_str()
                .is_some_and(|text| text.contains("形象 10 次")))
    );
    let visible = service.history(None, 50).unwrap();
    assert!(
        visible["messages"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["role"] == "assistant")
    );
    assert!(service.snapshot().unwrap()["error"].is_null());
    server.abort();
}
