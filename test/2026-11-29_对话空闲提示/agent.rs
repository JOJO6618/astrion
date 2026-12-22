use super::*;
use crate::conversation_idle::{LAST_FINISHED_AT, is_notice};

#[tokio::test]
async fn agent_sends_and_persists_idle_notice_before_user_input() {
    let dir = DataDir::new();
    let runtime = dir.runtime();
    dir.fixture();
    assert!(dir.disk(LEGACY_ID)["metadata"][LAST_FINISHED_AT].is_null());

    let failed = manual_task(&runtime, LEGACY_ID);
    runtime
        .store()
        .unwrap()
        .finish(&failed, Err("synthetic failure".into()))
        .unwrap();
    assert!(dir.disk(LEGACY_ID)["metadata"][LAST_FINISHED_AT].is_number());

    let last_finish = now() - 3601.0;
    dir.db()
        .set_field(LEGACY_ID, "metadata", LAST_FINISHED_AT, &json!(last_finish))
        .unwrap();
    let (model, server) = model();
    let peer = thread::spawn(move || {
        let (mut socket, body) = request(&server);
        stream_head(&mut socket);
        delta(
            &mut socket,
            json!({"content":"fixture answer"}),
            Some("stop"),
        );
        done(&mut socket);
        body
    });
    let (conversation, task) = accept(
        &runtime,
        json!({
            "conversation_id": LEGACY_ID, "message": "resume this conversation",
        }),
        model,
    );
    let result = terminal(&runtime, &task).await;
    assert_eq!(result["status"], "succeeded", "{result}");
    let body = peer.join().unwrap();
    let disk = dir.disk(&conversation);
    let stored = disk["messages"].as_array().unwrap();
    let index = stored.iter().position(is_notice).unwrap();
    let notice = &stored[index];
    assert_eq!(notice["metadata"]["starts_work"], false);
    assert_eq!(stored[index + 1]["content"], "resume this conversation");
    let lines: Vec<_> = notice["content"].as_str().unwrap().lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("上次对话结束时间为 "));
    assert!(lines[1].starts_with("用户现发送消息的时间为 "));
    assert!(body["messages"].as_array().unwrap().windows(2).any(|pair| {
        pair[0]["role"] == "user"
            && pair[0]["content"] == format!("<astrion_notice source=\"conversation_idle_notice\">\n{}\n</astrion_notice>", notice["content"].as_str().unwrap())
            && pair[1]["role"] == "user"
            && pair[1]["content"] == stored[index + 1]["content"]
    }));
    assert!(!result["events"].as_array().unwrap().iter().any(|event| {
        event["data"]["content"] == notice["content"]
            || event["data"]["message"] == notice["content"]
    }));
    assert!(disk["metadata"][LAST_FINISHED_AT].as_f64().unwrap() - last_finish >= 3600.0);
}

#[tokio::test]
async fn agent_idle_notice_survives_compression_before_first_reply() {
    let dir = DataDir::new();
    let runtime = dir.runtime();
    dir.fixture();
    let mut database = dir.db();
    database
        .set_field(
            LEGACY_ID,
            "metadata",
            LAST_FINISHED_AT,
            &json!(now() - 3601.0),
        )
        .unwrap();
    database
        .set_field(LEGACY_ID, "metadata", "compress_limit_tokens", &json!(1000))
        .unwrap();
    database
        .set_field(
            LEGACY_ID,
            "token_statistics",
            "current_context_tokens",
            &json!(1200),
        )
        .unwrap();
    drop(database);

    let (model, server) = model();
    let peer = thread::spawn(move || {
        let (mut socket, _) = request(&server);
        stream_head(&mut socket);
        delta(
            &mut socket,
            json!({"content":"fixture summary"}),
            Some("stop"),
        );
        done(&mut socket);
        drop(socket);
        let (mut socket, body) = request(&server);
        stream_head(&mut socket);
        delta(
            &mut socket,
            json!({"content":"fixture answer"}),
            Some("stop"),
        );
        done(&mut socket);
        body
    });
    let (_, task) = accept(
        &runtime,
        json!({
            "conversation_id": LEGACY_ID, "message": "resume after compression",
        }),
        model,
    );
    let result = terminal(&runtime, &task).await;
    assert_eq!(result["status"], "succeeded", "{result}");
    let body = peer.join().unwrap();
    let disk = dir.disk(LEGACY_ID);
    assert_eq!(disk["metadata"]["compression_count"], 1);
    let stored = disk["messages"].as_array().unwrap();
    let index = stored.iter().position(is_notice).unwrap();
    assert_eq!(stored[index + 1]["content"], "resume after compression");
    assert!(body["messages"].as_array().unwrap().windows(2).any(|pair| {
        pair[0]["role"] == "user"
            && pair[0]["content"] == format!("<astrion_notice source=\"conversation_idle_notice\">\n{}\n</astrion_notice>", stored[index]["content"].as_str().unwrap())
            && pair[1]["role"] == "user"
            && pair[1]["content"] == "resume after compression"
    }));
}
