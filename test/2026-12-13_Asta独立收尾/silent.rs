//! Exercise the two wire protocols against the actual Asta inbox, tool loop and store.
use super::*;

async fn exercise_silent(responses: bool) {
    let fixture = Fixture::new();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let started = Arc::new(Notify::new());
    let queued = Arc::new(Notify::new());
    let handler = {
        let requests = requests.clone();
        let (started, queued) = (started.clone(), queued.clone());
        move |axum::Json(body): axum::Json<Value>| {
            let index = {
                let mut seen = requests.lock().unwrap();
                seen.push(body);
                seen.len() - 1
            };
            let (started, queued) = (started.clone(), queued.clone());
            async move {
                let calls = match index {
                    0 => vec![
                        (
                            "update_project_memory",
                            json!({
                                "intent":"Record Dream finding", "workspace_id":"default",
                                "name":"dream_note", "description":"Fixture", "content":"Recorded silently"
                            }),
                        ),
                        finish(),
                    ],
                    1 => vec![finish()],
                    2 => vec![
                        finish(),
                        (
                            "read_mediafile",
                            json!({"intent":"Check", "path":"missing.png"}),
                        ),
                    ],
                    3 => vec![finish()],
                    4 => vec![("end_turn", json!({"unexpected":true}))],
                    5 => vec![finish()],
                    6 => {
                        started.notify_one();
                        queued.notified().await;
                        vec![finish()]
                    }
                    // Guidance must both cancel the first finish and prohibit a silent retry.
                    7 => vec![finish()],
                    8 => vec![text("Answered guidance"), finish()],
                    9 => vec![finish()],
                    10 => vec![text("Answered user")],
                    11 => vec![finish()],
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
    for (id, count) in [
        ("memory", 1),
        ("quiet", 2),
        ("failed-batch", 4),
        ("bad-arguments", 6),
        ("guidance", 9),
        ("human", 12),
    ] {
        if id == "human" {
            service
                .accept_user(&json!({"message_id":id,"message":"Please reply"}))
                .unwrap();
        } else {
            service
                .queue(&json!({"id":id, "source":"dream", "created_at":1.0,
                "content":format!("<dream_report>{id}</dream_report>")}))
                .unwrap();
        }
        service.flush().unwrap();
        if id == "guidance" {
            tokio::time::timeout(Duration::from_secs(5), started.notified())
                .await
                .unwrap();
            service
                .accept_user(&json!({"message_id":"during-finish","message":"New human guidance"}))
                .unwrap();
            service.flush().unwrap();
            queued.notify_one();
        }
        tokio::time::timeout(Duration::from_secs(8), async {
            while service.snapshot().unwrap()["running"] == true {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        let snapshot = service.snapshot().unwrap();
        assert!(snapshot["error"].is_null(), "{id}: {}", snapshot["error"]);
        assert_eq!(requests.lock().unwrap().len(), count, "{id}");
        if count <= 6 {
            assert!(
                service.history(None, 10).unwrap()["messages"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
    }
    let seen = requests.lock().unwrap();
    let end_tools: Vec<_> = seen[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| if responses { t } else { &t["function"] })
        .filter(|t| t["name"] == "end_turn")
        .collect();
    assert_eq!(end_tools.len(), 1);
    assert_eq!(end_tools[0]["parameters"]["properties"], json!({}));
    assert_eq!(end_tools[0]["parameters"]["additionalProperties"], false);
    assert!(seen[7].to_string().contains("New human guidance"));
    drop(seen);
    let snapshot = service.snapshot().unwrap();
    let history = runtime
        .session_history("asta", snapshot["conversation_id"].as_str().unwrap())
        .unwrap();
    let result = |id: &str| -> Value {
        let row = history["conversation"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["tool_call_id"] == id)
            .unwrap_or_else(|| panic!("Missing result {id}"));
        serde_json::from_str(row["content"].as_str().unwrap()).unwrap()
    };
    assert_eq!(result("end-0-0")["success"], true);
    assert_eq!(result("end-0-1")["end_turn_requested"], true);
    assert_eq!(result("end-2-1")["success"], false);
    assert_eq!(result("end-4-0")["error_code"], "invalid_arguments");
    assert_eq!(result("end-7-0")["error_code"], "asta_reply_pending");
    assert_eq!(result("end-9-0")["error_code"], "asta_reply_pending");
    assert_eq!(result("end-11-0")["success"], true);
    let timeline = service.history(None, 10).unwrap();
    let sent: Vec<_> = timeline["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "assistant")
        .map(|m| m["text"].as_str().unwrap())
        .collect();
    assert_eq!(sent, ["Answered guidance", "Answered user"]);
    server.abort();
}

#[tokio::test]
async fn asta_chat_silent_finish() {
    exercise_silent(false).await;
}

#[tokio::test]
async fn asta_responses_silent_finish() {
    exercise_silent(true).await;
}

#[test]
fn end_turn_has_no_visible_activity_and_old_send_flag_is_rejected() {
    use crate::runtime::AgentTools;
    let fixture = Fixture::new();
    let tools = tools::Tools {
        base: crate::tools::ToolSet::for_workspace(&fixture.project, &fixture.data).unwrap(),
    };
    let (_, mut args) = text("reply");
    args["end_turn"] = json!(true);
    assert!(
        tools
            .validate(SEND, &args)
            .unwrap_err()
            .contains("end_turn()")
    );
    let (sender, mut receiver) = tokio::sync::broadcast::channel(2);
    let mut tracker = activity::Tracker::new(sender);
    tracker.apply(
        "task",
        "tool_start",
        &json!({"id":"finish","name":"end_turn"}),
    );
    assert!(tracker.current().is_none());
    assert!(receiver.try_recv().is_err());
}
