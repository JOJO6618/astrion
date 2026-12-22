use super::*;
use axum::{Router, routing::post};
use std::{sync::Mutex, time::Duration};
use tokio::sync::Notify;

const SEND: &str = "send_message_to_user";

#[path = "../2026-12-13_Asta独立收尾/silent.rs"]
mod silent;

fn text(text: &str) -> (&'static str, Value) {
    (SEND, json!({"intent":"Reply","type":"text","text":text}))
}

fn finish() -> (&'static str, Value) {
    ("end_turn", json!({}))
}

pub(super) fn chat_reply(index: usize, reply: &str) -> String {
    stream(false, index, &[text(reply), finish()])
}

fn stream(responses: bool, request: usize, calls: &[(&str, Value)]) -> String {
    let mut events = Vec::new();
    for (index, (name, arguments)) in calls.iter().enumerate() {
        let id = format!("end-{request}-{index}");
        if responses {
            let item = json!({"type":"function_call","id":format!("fc_{id}"),"call_id":id,
                "name":name,"arguments":arguments.to_string(),"status":"completed"});
            events.push(
                json!({"type":"response.output_item.added","output_index":index,"item":item}),
            );
            events
                .push(json!({"type":"response.output_item.done","output_index":index,"item":item}));
        } else {
            let call = json!({"index":index,"id":id,"type":"function",
                "function":{"name":name,"arguments":arguments.to_string()}});
            events.push(
                json!({"choices":[{"index":0,"delta":{"tool_calls":[call]},"finish_reason":null}]}),
            );
        }
    }
    if responses {
        events.push(
            json!({"type":"response.completed","response":{"status":"completed","output":[],
            "usage":{"input_tokens":100,"output_tokens":5,"total_tokens":105}}}),
        );
    } else {
        let reason = if calls.is_empty() {
            "stop"
        } else {
            "tool_calls"
        };
        events.push(
            json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}],
            "usage":{"prompt_tokens":100,"completion_tokens":5,"total_tokens":105}}),
        );
    }
    events
        .into_iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

async fn start(
    fixture: &Fixture,
    responses: bool,
    handler: axum::routing::MethodRouter,
) -> (Runtime, Asta, tokio::task::JoinHandle<()>) {
    let route = if responses {
        "/responses"
    } else {
        "/chat/completions"
    };
    let app = Router::new().route(route, handler);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let key = if responses {
        state::save(
            &fixture.root.join("config/providers_catalog.json"),
            &json!({"providers":[{
                "id":"fixture","protocol_map":{"fixture":"responses"}
            }]}),
        )
        .unwrap();
        state::save(&fixture.data.join("providers.json"), &json!({"providers":{"fixture":{
            "catalog_id":"fixture","base_url":base,"api_key":"synthetic","models":[{"id":"fixture"}]
        }}})).unwrap();
        "fixture/fixture"
    } else {
        state::save(
            &fixture.root.join("config/custom_models.json"),
            &json!({"models":[{
                "model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"
            }]}),
        )
        .unwrap();
        "fixture"
    };
    let runtime = Runtime::open(&fixture.data).unwrap();
    let service = fixture.service(runtime.clone());
    service
        .configure(&json!({"enabled":true,"model":key}))
        .unwrap();
    let mut saved = service.state().unwrap();
    saved.welcomed = true;
    service.persist(&saved).unwrap();
    drop(saved);
    (runtime, service, server)
}

async fn exercise(responses: bool) {
    let fixture = Fixture::new();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let batch_started = Arc::new(Notify::new());
    let guidance_queued = Arc::new(Notify::new());
    let handler = {
        let requests = requests.clone();
        let batch_started = batch_started.clone();
        let guidance_queued = guidance_queued.clone();
        move |axum::Json(body): axum::Json<Value>| {
            let index = {
                let mut requests = requests.lock().unwrap();
                requests.push(body);
                requests.len() - 1
            };
            let batch_started = batch_started.clone();
            let guidance_queued = guidance_queued.clone();
            async move {
                let calls = match index {
                    0 => vec![text("Single final reply"), finish()],
                    1 => vec![
                        text("Choose how to continue"),
                        (
                            SEND,
                            json!({
                                "intent":"Ask a question","type":"card",
                                "card":{"type":"ask_user","question":"How should I continue?","options":["Continue","Pause"]}
                            }),
                        ),
                        finish(),
                    ],
                    2 => vec![
                        finish(),
                        text("Marked before another tool"),
                        ("list_workspaces", json!({"intent":"List workspaces"})),
                    ],
                    3 => vec![
                        text("Only part of the batch succeeded"),
                        finish(),
                        (
                            "read_mediafile",
                            json!({
                                "intent":"Read missing image","path":"missing.png"
                            }),
                        ),
                    ],
                    4 => vec![text("The image was unavailable"), finish()],
                    5 => vec![
                        (
                            SEND,
                            json!({"intent":"Send missing file","type":"file",
                        "attachments":[{"path":"missing.png"}]}),
                        ),
                        finish(),
                    ],
                    6 => vec![text("The file was unavailable"), finish()],
                    7 => vec![text("Progress update")],
                    8 => vec![],
                    9 => {
                        batch_started.notify_one();
                        guidance_queued.notified().await;
                        vec![text("Reply to original request"), finish()]
                    }
                    10 => vec![text("Reply to new guidance"), finish()],
                    11 => {
                        let mut intro = json!({"intent":"Introduce avatar settings","text":"Unsent introduction"});
                        if responses {
                            intro["type"] = Value::Null;
                        }
                        vec![
                            (SEND, intro),
                            (
                                SEND,
                                json!({"intent":"Show avatar settings","type":"card","card":{"type":"avatar"}}),
                            ),
                            ("list_workspaces", json!({"intent":"List workspaces"})),
                            finish(),
                        ]
                    }
                    12 => vec![
                        text("Recovered introduction"),
                        (
                            SEND,
                            json!({"intent":"Show avatar settings","type":"card","card":{"type":"avatar"}}),
                        ),
                        finish(),
                    ],
                    _ => vec![],
                };
                (
                    [("content-type", "text/event-stream")],
                    stream(responses, index, &calls),
                )
            }
        }
    };
    let (runtime, service, server) = start(&fixture, responses, post(handler)).await;
    for (id, expected_requests) in [
        ("single", 1),
        ("card-batch", 2),
        ("marked-first", 3),
        ("failed-tool", 5),
        ("failed-send", 7),
        ("no-finish-request", 9),
        ("guidance", 11),
        ("missing-send-type", 13),
    ] {
        service
            .accept_user(&json!({"message_id":id,"message":id}))
            .unwrap();
        service.flush().unwrap();
        if id == "guidance" {
            tokio::time::timeout(Duration::from_secs(5), batch_started.notified())
                .await
                .unwrap();
            service
                .accept_user(
                    &json!({"message_id":"during-send","message":"Please handle this new input"}),
                )
                .unwrap();
            service.flush().unwrap();
            guidance_queued.notify_one();
        }
        tokio::time::timeout(Duration::from_secs(8), async {
            while requests.lock().unwrap().len() < expected_requests
                || service.snapshot().unwrap()["running"] == true
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap_or_else(|error| {
            panic!(
                "{id}: {error}, requests={}, snapshot={}",
                requests.lock().unwrap().len(),
                service.snapshot().unwrap()
            )
        });
        assert_eq!(requests.lock().unwrap().len(), expected_requests, "{id}");
        assert!(service.snapshot().unwrap()["error"].is_null(), "{id}");
        let store = runtime.store().unwrap();
        let task = store
            .tasks
            .values()
            .max_by(|a, b| a.start.created_at.total_cmp(&b.start.created_at))
            .unwrap();
        assert!(task.status == Status::Succeeded, "{id}");
    }

    let requests = requests.lock().unwrap();
    let schema = requests[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|tool| {
            let function = if responses { tool } else { &tool["function"] };
            (function["name"] == SEND).then_some(&function["parameters"])
        })
        .unwrap();
    let expected_type = if responses {
        json!(["boolean", "null"])
    } else {
        json!("boolean")
    };
    assert_eq!(schema["properties"]["notify"]["type"], expected_type);
    assert!(schema["properties"].get("end_turn").is_none());
    assert!(
        !schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "end_turn")
    );
    assert!(requests[4].to_string().contains("end-3-2"));
    assert!(requests[6].to_string().contains("end-5-0"));
    assert!(
        requests[10]
            .to_string()
            .contains("Please handle this new input")
    );
    let (messages, id_key, result_key) = if responses {
        (&requests[12]["input"], "call_id", "output")
    } else {
        (&requests[12]["messages"], "tool_call_id", "content")
    };
    let result = |id: &str| -> Value {
        let output = messages
            .as_array()
            .unwrap()
            .iter()
            .find_map(|row| {
                (row[id_key] == id)
                    .then(|| row[result_key].as_str())
                    .flatten()
            })
            .unwrap_or_else(|| panic!("Missing tool result for {id}"));
        serde_json::from_str(output).unwrap()
    };
    assert_eq!(
        result("end-11-0"),
        json!({"success":false,"error_code":"invalid_arguments","error":"type is required"})
    );
    assert_eq!(
        result("end-11-1")["error_code"],
        "asta_introduction_not_delivered"
    );
    assert_eq!(result("end-11-2")["success"], true);
    drop(requests);

    let timeline = service.history(None, 30).unwrap();
    let visible: Vec<_> = timeline["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["role"] == "assistant")
        .collect();
    assert_eq!(visible.len(), 12);
    assert!(visible.iter().all(|row| row["status"] == "sent"));
    assert_eq!(visible[1]["text"], "Choose how to continue");
    assert_eq!(visible[2]["card"]["type"], "ask_user");
    assert_eq!(visible[9]["text"], "Reply to new guidance");
    assert_eq!(visible[10]["text"], "Recovered introduction");
    assert_eq!(visible[11]["card"]["type"], "avatar");

    let snapshot = service.snapshot().unwrap();
    let history = runtime
        .session_history("asta", snapshot["conversation_id"].as_str().unwrap())
        .unwrap();
    let tool_results: Vec<_> = history["conversation"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["role"] == "tool")
        .collect();
    assert!(
        tool_results
            .iter()
            .any(|row| row["tool_call_id"] == "end-2-2"),
        "A later tool in the batch must finish and persist"
    );
    assert!(
        tool_results
            .iter()
            .any(|row| row["tool_call_id"] == "end-10-1"),
        "The final tool result must persist before closing"
    );
    server.abort();
}

#[tokio::test]
async fn asta_chat_end_turn_checks_batch_and_skips_follow_up_request() {
    exercise(false).await;
}

#[tokio::test]
async fn asta_responses_end_turn_checks_batch_and_skips_follow_up_request() {
    exercise(true).await;
}
