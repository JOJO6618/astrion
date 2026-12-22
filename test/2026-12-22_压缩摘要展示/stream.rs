use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compression_stream_snapshot_resumes_at_cursor_and_keeps_the_same_handoff() {
    let dir = DataDir::new();
    let runtime = dir.runtime();
    dir.fixture();
    let mut db = dir.db();
    db.set_field(LEGACY_ID, "metadata", "compress_limit_tokens", &json!(1000))
        .unwrap();
    db.set_field(
        LEGACY_ID,
        "token_statistics",
        "current_context_tokens",
        &json!(1200),
    )
    .unwrap();
    drop(db);
    let (model, server) = model();
    let (release, gate) = mpsc::channel();
    let peer = thread::spawn(move || {
        let (mut socket, _) = request(&server);
        stream_head(&mut socket);
        delta(&mut socket, json!({"content":"first "}), None);
        socket.flush().unwrap();
        gate.recv_timeout(TIMEOUT).unwrap();
        delta(&mut socket, json!({"content":"second"}), Some("stop"));
        done(&mut socket);
        drop(socket);
        let (mut socket, _) = request(&server);
        stream_head(&mut socket);
        delta(&mut socket, json!({"content":"answer"}), Some("stop"));
        done(&mut socket);
    });
    let (_, task) = accept(
        &runtime,
        json!({"conversation_id":LEGACY_ID,"message":"continue"}),
        model,
    );
    poll_until(&runtime, &task, |row| {
        row["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["type"] == "compression_delta")
    })
    .await;
    let view = runtime.web_snapshot(WORKSPACE, LEGACY_ID).unwrap();
    let stream = &view.compression["stream"];
    assert_eq!(stream["text"], "first ");
    let id = stream["summary_id"].as_str().unwrap();
    assert!(!id.is_empty());
    assert!(
        !view.document["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["message_id"] == id)
    );
    let cursor = view.activity.unwrap()["next_offset"].as_u64().unwrap();
    release.send(()).unwrap();
    let result = terminal(&runtime, &task).await;
    assert_eq!(result["status"], "succeeded", "{result}");
    peer.join().unwrap();
    let tail = runtime.poll_task(WORKSPACE, &task, cursor).unwrap();
    let events = tail["data"]["events"].as_array().unwrap();
    let deltas: Vec<_> = events
        .iter()
        .filter(|e| e["type"] == "compression_delta")
        .map(|e| &e["data"]["text"])
        .collect();
    assert_eq!(deltas, [&json!("second")]);
    let finished = &events
        .iter()
        .find(|e| e["type"] == "compression_finished")
        .unwrap()["data"];
    assert_eq!(finished["summary_id"], id);
    assert_eq!(finished["summary_text"], "first second");
    let view = runtime.web_snapshot(WORKSPACE, LEGACY_ID).unwrap();
    assert_eq!(view.compression["in_progress"], false);
    let row = view.document["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["message_id"] == id)
        .unwrap();
    assert_eq!(row["metadata"]["summary_text"], "first second");
}

#[test]
fn compression_retry_discards_partial_text_and_only_marks_compression_errors() {
    let dir = DataDir::new();
    let runtime = dir.runtime();
    let session = runtime.create_session(WORKSPACE, &json!({})).unwrap();
    let id = session["conversation_id"].as_str().unwrap();
    let job = manual_task(&runtime, id);
    let mut store = runtime.store().unwrap();
    let task = store.tasks.get_mut(&job).unwrap();
    task.compression_stage = Some("generating_summary");
    task.emit("compression_state", json!({"in_progress":true}));
    let first = task.compression_stream.id.clone();
    task.emit("compression_delta", json!({"text":"discard"}));
    for retry in 1..=9 {
        let attempt = crate::model::retry::Attempt::new(retry, true);
        task.emit("compression_retry", attempt.start_event());
        let state = task.compression_stream.snapshot();
        assert_eq!(state["text"], "");
        assert_eq!(state["retry"], retry);
        assert_eq!(state["max_retries"], 9);
        assert_eq!(state["retry_waiting"], true);
        assert_eq!(state["summary_id"], first);
        task.emit("compression_delta", json!({"text":"new"}));
        assert_eq!(task.compression_stream.snapshot()["retry_waiting"], false);
    }
    task.emit(
        "compression_state",
        json!({"in_progress":false,"error":"failed"}),
    );
    assert!(task.compression_stream.id.is_empty());
    task.emit("error", json!({"retry":false}));
    assert_eq!(
        task.activity(0)["events"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["data"]["compression_failed"],
        true
    );
    task.emit("compression_state", json!({"in_progress":true}));
    assert_ne!(task.compression_stream.id, first);
    task.emit("compression_finished", json!({}));
    task.emit("error", json!({"retry":false}));
    assert!(
        task.activity(0)["events"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["data"]["compression_failed"]
            .is_null()
    );
}
