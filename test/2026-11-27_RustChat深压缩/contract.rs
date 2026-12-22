use super::*;

fn response_with_usage(content: &str, usage: Value) -> String {
    let text = json!({"choices":[{"index":0,"delta":{"content":content},"finish_reason":"stop"}]});
    let usage = json!({"choices":[],"usage":usage});
    format!("data: {text}\n\ndata: {usage}\n\ndata: [DONE]\n\n")
}

fn usage_updates(task: &Value) -> Vec<&Value> {
    task["data"]["events"].as_array().unwrap().iter()
        .filter(|event| event["type"] == "token_update")
        .map(|event| &event["data"])
        .collect()
}

fn assert_token_statistics(event: &Value, saved: &Value) {
    let mut statistics = event.as_object().unwrap().clone();
    for field in ["task_id", "task_type", "conversation_id", "workspace_id"] {
        statistics.shift_remove(field);
    }
    assert_eq!(&Value::Object(statistics), saved);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_reuses_and_extends_its_branch_summary_before_regular_generation() {
    let data = DataDir::new();
    let mut fixture = data.write_fixture();
    let initial = "first request retained on disk";
    let older_answer = "oversized response ".repeat(500);
    fixture["messages"][0]["content"] = json!(initial);
    fixture["messages"][1]["content"] = json!(older_answer);
    fixture["metadata"]["chat"]["summaries"] = json!([
        {"id":"elsewhere","valid":true,"message_ids":["different_branch","msg_answer_1"],"content":"must not use"},
    ]);
    fixture["metadata"]["compress_limit_tokens"] = json!(6_000);
    fixture["token_statistics"] = json!({
        "total_input_tokens": 400, "total_output_tokens": 40, "total_cached_input_tokens": 30,
        "cache_exempt_input_tokens": 4, "current_context_tokens": 280,
    });
    data.save(&fixture);
    let (model, server) = MockModel::start(3, None);
    let server = server.serve_streams(vec![
        response_with_usage("compact continuity facts", json!({
            "prompt_tokens": 321, "completion_tokens": 17,
            "prompt_tokens_details":{"cached_tokens":123}, "current_context_tokens": 321,
        })),
        response_with_usage("short follow-up", json!({
            "prompt_tokens": 91, "completion_tokens": 11,
            "cached_input_tokens": 9, "cache_exempt_input_tokens": 2,
        })),
        response_with_usage("continued from archive", json!({
            "prompt_tokens": 104, "completion_tokens": 13,
            "prompt_tokens_details":{"cached_tokens":10}, "current_context_tokens": 111,
        })),
    ]);
    let mode = mode(&data, model);
    let request = send(&mode, CONVERSATION, "compact-before-send", "user three", Some("msg_answer_2"));
    let finished = wait_task(&mode, request["task_id"].as_str().unwrap()).await;
    assert_eq!(finished["data"]["status"], "succeeded", "{finished}");
    let events = finished["data"]["events"].as_array().unwrap();
    let compression_states: Vec<_> = events.iter().filter(|event| event["type"] == "compression_state")
        .map(|event| event["data"]["in_progress"].as_bool().unwrap()).collect();
    assert_eq!(compression_states, [true, false]);
    let deltas = events.iter().filter(|e| e["type"] == "compression_delta").collect::<Vec<_>>();
    assert_eq!(deltas.iter().filter_map(|e| e["data"]["text"].as_str()).collect::<String>(), "compact continuity facts");
    let updates = usage_updates(&finished);
    assert_eq!(updates.len(), 2);
    assert_eq!(updates[0]["total_input_tokens"], 721);
    assert_eq!(updates[0]["total_output_tokens"], 57);
    assert_eq!(updates[0]["total_cached_input_tokens"], 153);
    assert_eq!(updates[0]["current_context_tokens"], 280);
    let saved = data.raw(CONVERSATION);
    assert_token_statistics(updates[1], &saved["token_statistics"]);
    assert_eq!(updates[1]["total_input_tokens"], 812);
    assert_eq!(updates[1]["total_output_tokens"], 68);
    assert_eq!(updates[1]["total_cached_input_tokens"], 162);
    assert_eq!(updates[1]["current_context_tokens"], 91);
    let latest = &saved["metadata"]["chat"]["summaries"][1];
    let input = saved["messages"].as_array().unwrap().iter().find(|m| m["content"] == "user three").unwrap();
    assert_eq!(latest["after_message_id"], input["message_id"]);
    assert_eq!(latest["id"], deltas[0]["data"]["summary_id"]);
    assert_eq!(latest["message_ids"], json!(["msg_user_1", "msg_answer_1"]));
    assert_eq!(latest["content"], "compact continuity facts");
    assert_eq!(saved["messages"][0]["content"], initial);
    assert_eq!(saved["messages"][1]["content"], older_answer);

    let parent = saved["metadata"]["chat"]["latest_leaf_id"].as_str();
    let request = send(&mode, CONVERSATION, "use-archive", "user four", parent);
    let finished = wait_task(&mode, request["task_id"].as_str().unwrap()).await;
    assert_eq!(finished["data"]["status"], "succeeded", "{finished}");
    let persisted = data.raw(CONVERSATION);
    let stats = &persisted["token_statistics"];
    let updates = usage_updates(&finished);
    assert_eq!(updates.len(), 1);
    assert_token_statistics(updates[0], stats);
    assert_eq!(stats["total_tokens"], 997);
    assert_eq!(stats["total_input_tokens"], 916);
    assert_eq!(stats["total_output_tokens"], 81);
    assert_eq!(stats["total_cached_input_tokens"], 172);
    assert_eq!(stats["cache_exempt_input_tokens"], 6);
    assert_eq!(stats["current_context_tokens"], 111);

    let ledger_path = data.0.join("api_costs").join(format!("{CONVERSATION}.json"));
    let ledger: Value = serde_json::from_slice(&fs::read(ledger_path).unwrap()).unwrap();
    let requests = ledger["requests"].as_object().unwrap();
    assert_eq!(requests.len(), 1);
    let summary_request = requests.values().next().unwrap();
    assert_eq!(summary_request["input_tokens"], 321);
    assert_eq!(summary_request["output_tokens"], 17);

    let captured = server.join().unwrap();
    assert!(captured[0]["tools"].is_null());
    assert_eq!(captured[0]["messages"][1]["content"], initial);
    assert_eq!(captured[0]["messages"][2]["content"], older_answer);
    for request in &captured[1..] {
        let messages = request["messages"].as_array().unwrap();
        assert!(messages[0]["content"].as_str().unwrap().contains("当前模型"));
        assert!(messages[1]["content"].as_str().unwrap().contains("compact continuity facts"));
        assert!(!messages.iter().any(|message| message["content"] == initial || message["content"] == older_answer));
        assert!(!messages.iter().any(|message| message["content"] == "must not use"));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejected_chat_summary_still_records_usage() {
    let data = DataDir::new();
    let mut fixture = data.write_fixture();
    fixture["messages"][1]["content"] = json!("oversized old response ".repeat(500));
    fixture["metadata"]["compress_limit_tokens"] = json!(6_000);
    fixture.as_object_mut().unwrap().shift_remove("token_statistics");
    data.save(&fixture);
    let (model, server) = MockModel::start(1, None);
    // An oversized summary is a permanent error: it must fail this one request
    // without spending retries, while still counting the reported usage.
    let server = server.serve_streams(vec![response_with_usage(
        &"oversized summary ".repeat(12_000), json!({
            "prompt_tokens": 200, "completion_tokens": 3,
        }))]);
    let mode = mode(&data, model);
    let request = send(&mode, CONVERSATION, "reject-summary", "continue", Some("msg_answer_2"));
    let finished = wait_task(&mode, request["task_id"].as_str().unwrap()).await;
    assert_eq!(finished["data"]["status"], "failed", "{finished}");
    assert!(finished["data"]["error"].as_str().unwrap().contains("oversized summary"));
    assert_eq!(server.join().unwrap().len(), 1);
    let saved = data.raw(CONVERSATION);
    assert_eq!(saved["metadata"]["chat"]["summaries"], json!([]));
    let stats = &saved["token_statistics"];
    let updates = usage_updates(&finished);
    assert_eq!(updates.len(), 1);
    assert_token_statistics(updates[0], stats);
    assert_eq!(stats["total_tokens"], 203);
    assert!(stats.get("current_context_tokens").is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn edit_invalidates_an_archived_summary_without_destroying_history() {
    let data = DataDir::new();
    let mut fixture = data.write_fixture();
    fixture["metadata"]["chat"]["summaries"] = json!([
        {"id":"archive","valid":true,"message_ids":["msg_user_1","msg_answer_1"],"content":"old summary"},
    ]);
    data.save(&fixture);
    let (model, server) = MockModel::start(1, None);
    let server = server.serve_script(vec![json!({"content":"fresh from edited history"})]);
    let mode = mode(&data, model);
    mode.storage(|paths| tree::edit(paths, CONVERSATION, "edit-for-summary", "msg_user_1",
        "edited ancestor", None, crate::chat_mode::tasks::now())).unwrap();
    let request = send(&mode, CONVERSATION, "continue-edited", "more", Some("msg_answer_2"));
    let finished = wait_task(&mode, request["task_id"].as_str().unwrap()).await;
    assert_eq!(finished["data"]["status"], "succeeded", "{finished}");
    let captured = server.join().unwrap();
    let messages = captured[0]["messages"].as_array().unwrap();
    assert!(messages.iter().any(|message| message["content"] == "edited ancestor"));
    assert!(!messages.iter().any(|message| message["content"].as_str().unwrap_or_default().contains("old summary")));
    assert_eq!(data.raw(CONVERSATION)["metadata"]["chat"]["summaries"][0]["valid"], false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancellation_during_chat_compression_keeps_the_original_branch() {
    let data = DataDir::new();
    let mut fixture = data.write_fixture();
    fixture["messages"][1]["content"] = json!("oversized old response ".repeat(500));
    // Exercise an old conversation without a saved override.
    fs::write(data.0.join("personalization.json"), r#"{"chat_deep_compress_trigger_tokens":6000}"#).unwrap();
    data.save(&fixture);
    let (model, server) = MockModel::start(1, Some(Duration::from_millis(800)));
    let server = server.serve();
    let mode = mode(&data, model);
    let request = send(&mode, CONVERSATION, "cancel-summary", "continue", Some("msg_answer_2"));
    let task = request["task_id"].as_str().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let state = mode.runtime.poll_task("", task, 0).unwrap();
        if state["data"]["events"].as_array().unwrap().iter()
            .any(|event| event["type"] == "compression_state" && event["data"]["in_progress"] == true) {
            break;
        }
        assert!(Instant::now() < deadline, "{state}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    mode.runtime.cancel_task("", task).unwrap();
    let finished = wait_task(&mode, task).await;
    assert_eq!(finished["data"]["status"], "stopped", "{finished}");
    server.join().unwrap();
    let saved = data.raw(CONVERSATION);
    assert!(saved["metadata"]["chat"]["summaries"].as_array().unwrap().is_empty());
    assert_eq!(&saved["messages"].as_array().unwrap()[..4], fixture["messages"].as_array().unwrap());
    assert_eq!(saved["metadata"]["chat"]["active_turn_id"], Value::Null);
}
