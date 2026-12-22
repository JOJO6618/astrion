use std::{
    collections::VecDeque,
    convert::Infallible,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::Request,
    response::Response,
    routing::post,
};
use serde_json::{Value, json};
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};
use tower::ServiceExt;

use crate::{
    runtime::{ModelConfig, Runtime},
    usage::test_support::Scratch,
};

use super::{CONVERSATION, DataDir, latest_turn, mode, send, wait_task};

struct Stream {
    first: String,
    tail: String,
    delay_ms: u64,
}

fn sse(value: Value) -> String {
    format!("data: {value}\n\n")
}

fn chat_stream(delta: Value, finish: &str, output: u64, delay_ms: u64) -> Stream {
    Stream {
        first: sse(json!({"choices":[{"index":0,"delta":delta}]})),
        tail: sse(
            json!({"choices":[{"index":0,"delta":{"content":if finish == "stop" { "answer" } else { "" }},"finish_reason":finish}]}),
        ) + &sse(
            json!({"choices":[],"usage":{"prompt_tokens":8,"completion_tokens":output,
                "completion_tokens_details":{"reasoning_tokens":2}}}),
        ) + "data: [DONE]\n\n",
        delay_ms,
    }
}

fn responses_stream(reasoning: Option<u64>) -> Stream {
    let mut usage = json!({"input_tokens":8,"output_tokens":20,"total_tokens":28});
    if let Some(reasoning) = reasoning {
        usage["output_tokens_details"]["reasoning_tokens"] = json!(reasoning);
    }
    Stream {
        first: sse(
            json!({"type":"response.output_text.delta","item_id":"msg_fixture","output_index":0,"content_index":0,"delta":"answer"}),
        ),
        tail: sse(
            json!({"type":"response.output_text.done","item_id":"msg_fixture","output_index":0,"content_index":0,"text":"answer"}),
        ) + &sse(
            json!({"type":"response.completed","response":{"id":"resp_fixture","usage":usage}}),
        ),
        delay_ms: 30,
    }
}

async fn upstream(
    protocol: &str,
    streams: Vec<Stream>,
) -> (ModelConfig, tokio::task::JoinHandle<()>) {
    let streams = Arc::new(Mutex::new(VecDeque::from(streams)));
    let app = Router::new().route(
        &format!("/v1/{protocol}"),
        post(move |_: Bytes| {
            let stream = streams
                .lock()
                .unwrap()
                .pop_front()
                .expect("unexpected model request");
            async move {
                let body = futures_util::stream::once(async move {
                    Ok::<_, Infallible>(Bytes::from(stream.first))
                });
                let tail = futures_util::stream::once(async move {
                    sleep(Duration::from_millis(stream.delay_ms)).await;
                    Ok::<_, Infallible>(Bytes::from(stream.tail))
                });
                use futures_util::StreamExt;
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from_stream(body.chain(tail)))
                    .unwrap()
            }
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/v1/{protocol}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (
        ModelConfig::fixed(endpoint, None, "work-speed-fixture".into()),
        server,
    )
}

async fn agent_run(runtime: &Runtime, model: ModelConfig) -> (Value, Value) {
    let task = runtime
        .create_task(
            "fixture",
            &json!({"message":"speed fixture","message_source":"user"}),
            model,
        )
        .unwrap();
    let task_id = task["data"]["task_id"].as_str().unwrap();
    let id = task["data"]["conversation_id"].as_str().unwrap();
    let data = timeout(Duration::from_secs(6), async {
        loop {
            let poll = runtime.poll_task("fixture", task_id, 0).unwrap();
            if poll["data"]["status"] != "running" {
                break poll["data"].clone();
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(data["status"], "succeeded", "{data}");
    let snapshot = runtime.web_snapshot("fixture", id).unwrap();
    (data, snapshot.document)
}

fn speed_events(task: &Value) -> Vec<&Value> {
    task["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["type"] == "token_update" && event["data"]["token_speed"].is_object())
        .collect()
}

#[tokio::test]
async fn agent_work_speed_is_weighted_and_published_before_completion() {
    let scratch = Scratch::new();
    let data = scratch.path("data");
    let runtime = Runtime::open(&data).unwrap();
    let tools = crate::tools::ToolSet::for_workspace(scratch.root(), &data).unwrap();
    runtime.bind_workspace_with_tools("fixture", scratch.root(), tools).unwrap();
    std::fs::write(scratch.path("fixture.txt"), "fixture").unwrap();
    let tool = json!({"tool_calls":[{"index":0,"id":"fixture_call","type":"function",
        "function":{"name":"read_file","arguments":r#"{"path":"fixture.txt","type":"read"}"#}}]});
    let (model, server) = upstream(
        "chat/completions",
        vec![
            chat_stream(tool, "tool_calls", 9, 25),
            chat_stream(json!({"reasoning_content":"thinking"}), "stop", 21, 70),
        ],
    )
    .await;
    let (task, history) = agent_run(&runtime, model).await;
    let events = speed_events(&task);
    assert_eq!(events.len(), 1);
    let timeline = task["events"].as_array().unwrap();
    let complete = timeline
        .iter()
        .find(|event| event["type"] == "task_complete")
        .unwrap();
    assert!(events[0]["idx"].as_u64().unwrap() < complete["idx"].as_u64().unwrap());
    let input = timeline
        .iter()
        .find(|event| event["data"]["is_task_input"] == true)
        .unwrap();
    let mut speed = events[0]["data"]["token_speed"].clone();
    assert_eq!(speed["message_id"], input["data"]["message_id"]);
    let input_row = history["messages"].as_array().unwrap().iter()
        .find(|row| row["message_id"] == input["data"]["message_id"]).unwrap();
    assert_eq!(speed["message_id"], input_row["message_id"]);
    speed.as_object_mut().unwrap().shift_remove("message_id");
    assert_eq!(speed, input_row["metadata"]["token_speed"]);
    assert_eq!(speed["requests"], 2);
    assert_eq!(speed["output_tokens"], 30);
    let duration = speed["duration_ms"].as_u64().unwrap();
    assert!(
        duration >= 90,
        "both delayed rounds must be counted: {speed}"
    );
    assert_eq!(
        speed["avg_tps"],
        (30_000.0 / duration as f64 * 10.0).round_ties_even() / 10.0
    );
    server.abort();
}

#[tokio::test]
async fn responses_work_speed_requires_reasoning_details() {
    let scratch = Scratch::new();
    let runtime = Runtime::open(scratch.path("data")).unwrap();
    runtime.bind_workspace("fixture", scratch.root()).unwrap();
    let (model, server) = upstream(
        "responses",
        vec![responses_stream(Some(13)), responses_stream(None)],
    )
    .await;
    let (task, history) = agent_run(&runtime, model.clone()).await;
    let input = history["messages"].as_array().unwrap().iter()
        .find(|row| row["content"] == "speed fixture").unwrap();
    let speed = &input["metadata"]["token_speed"];
    assert_eq!(speed_events(&task).len(), 1);
    assert_eq!(speed["output_tokens"], 7);
    assert!(speed["duration_ms"].as_u64().unwrap() > 0);
    let (task, history) = agent_run(&runtime, model).await;
    assert!(speed_events(&task).is_empty());
    assert!(
        history["messages"].as_array().unwrap().iter()
            .find(|row| row["content"] == "speed fixture").unwrap()["metadata"]
            .get("token_speed")
            .is_none()
    );
    server.abort();
}

#[tokio::test]
async fn chat_regeneration_preserves_each_reply_speed_in_terminal_and_refresh_views() {
    let data = DataDir::new();
    data.write_fixture();
    let (model, server) = upstream(
        "chat/completions",
        vec![
            chat_stream(json!({"reasoning_content":"first"}), "stop", 16, 25),
            chat_stream(json!({"reasoning_content":"second"}), "stop", 27, 60),
        ],
    )
    .await;
    let mode = mode(&data, model);
    let first = send(
        &mode,
        CONVERSATION,
        "speed-first",
        "question",
        Some("msg_answer_2"),
    );
    let first_task = first["task_id"].as_str().unwrap();
    assert_eq!(
        wait_task(&mode, first_task).await["data"]["status"],
        "succeeded"
    );
    let original = data.raw(CONVERSATION);
    let first_id = original["metadata"]["chat"]["latest_leaf_id"].clone();
    let regenerate = mode
        .create_task(
            &json!({"operation_id":"speed-regenerate","conversation_id":CONVERSATION,
        "regenerate_turn_id":latest_turn(&original),"message":""}),
        )
        .unwrap();
    let task_id = regenerate["task_id"].as_str().unwrap();
    assert_eq!(
        wait_task(&mode, task_id).await["data"]["status"],
        "succeeded"
    );
    let router = mode.router();
    for uri in [
        format!("/api/chat/tasks/{task_id}"),
        format!("/api/chat/conversations/{CONVERSATION}"),
    ] {
        let response = router
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(
            response.status().is_success(),
            "{uri}: {}",
            response.status()
        );
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        let view = &body["data"];
        let document = view.get("document").unwrap_or(&view["view"]["document"]);
        let active_id = &document["metadata"]["chat"]["latest_leaf_id"];
        assert_ne!(active_id, &first_id);
        let messages = document["messages"]
            .as_array()
            .expect("Chat snapshot messages");
        let speed = |id: &Value| {
            &messages
                .iter()
                .find(|message| message["message_id"] == *id)
                .unwrap()["metadata"]["token_speed"]
        };
        assert_eq!(speed(&first_id)["output_tokens"], 16, "{uri}");
        assert_eq!(speed(active_id)["output_tokens"], 27, "{uri}");
        assert!(speed(&first_id)["avg_tps"].as_f64().unwrap() > 0.0);
        assert!(speed(active_id)["avg_tps"].as_f64().unwrap() > 0.0);
    }
    server.abort();
}
