use super::*;
use crate::{usage::SpeedSample, workspace_catalog::RegisteredWorkspace};

#[tokio::test]
async fn final_guidance_rotates_one_timer_and_speed_sample_per_batch() {
    let fixture = Fixture::new();
    let runtime = &fixture.runtime;
    let ws = RegisteredWorkspace {
        id: "workspace".into(),
        label: "workspace".into(),
        path: fixture.workspace.clone(),
    };
    let session = runtime.create_session(&ws.id, &json!({})).unwrap();
    let id = session["conversation_id"].as_str().unwrap();
    let model = ModelConfig::fixed(
        "http://127.0.0.1:9/v1/chat/completions".into(),
        None,
        "fixture".into(),
    );
    let admission = TaskAdmission {
        first_submission: None,
        exclusive_workspace: false,
        title: None,
        metadata: None,
        new_conversation_id: None,
        user_message_metadata: None,
        tools: std::sync::Arc::new(runtime.tools.clone()),
    };
    let key = runtime
        .admit_task(
            &mut runtime.store().unwrap(),
            &ws.id,
            &json!({"conversation_id":id,"message":"first"}),
            &model,
            admission,
            None,
        )
        .unwrap()
        .task_id;
    let record = |tokens| {
        let mut store = runtime.store().unwrap();
        let task = store.tasks.get_mut(&key).unwrap();
        task.work_has_output = true;
        task.work_speed.record(SpeedSample {
            output_tokens: Some(tokens),
            duration_ms: Some(1000),
        });
    };
    let send = |text| {
        runtime
            .enqueue_guidance(&ws, &key, &json!({"message":text}), None, None)
            .unwrap();
    };
    let reply = |text| json!({"role":"assistant","content":text});
    record(11);
    send("repeat");
    send("repeat");
    send("last");
    let model_rows = runtime
        .guidance_after_response(&key, Some(reply("A")))
        .await
        .unwrap();
    assert_eq!(
        model_rows
            .iter()
            .map(|m| m["content"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["repeat", "repeat", "last"]
    );
    let snapshot = runtime.web_snapshot(&ws.id, id).unwrap();
    let rows = snapshot.document["messages"].as_array().unwrap();
    let batch = &rows[rows.len() - 3..];
    assert_eq!(rows[rows.len() - 4]["content"], "A");
    for row in &batch[..2] {
        assert_eq!(row["metadata"]["starts_work"], false);
        assert_eq!(row["metadata"]["guidance_lead_in"], true);
        assert!(row["metadata"].get("work_timer").is_none());
    }
    let anchor = &batch[2];
    assert_eq!(anchor["metadata"]["starts_work"], true);
    assert_eq!(anchor["metadata"]["work_timer"]["status"], "working");
    assert_eq!(
        snapshot.activity.unwrap()["awaiting_work_message_id"],
        anchor["message_id"]
    );
    record(22);
    send("third");
    runtime
        .guidance_after_response(&key, Some(reply("B")))
        .await
        .unwrap();
    record(33);
    let mut store = runtime.store().unwrap();
    store
        .finish_with_activity(&key, Ok(vec![reply("C")]), json!({}))
        .unwrap();
    let doc = store.read(&ws.id, id).unwrap();
    let rounds: Vec<_> = doc.raw()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["metadata"]["work_timer"].is_object())
        .collect();
    assert_eq!(rounds.len(), 3);
    let events = store.tasks[&key].activity(0);
    let completed: Vec<_> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "work_timer_completed")
        .collect();
    assert_eq!(completed.len(), 3);
    for (i, text) in ["first", "last", "third"].iter().enumerate() {
        let meta = &rounds[i]["metadata"];
        assert_eq!(rounds[i]["content"], *text);
        assert_eq!(meta["work_timer"]["status"], "completed");
        assert_eq!(meta["token_speed"]["requests"], 1);
        assert_eq!(meta["token_speed"]["output_tokens"], (i + 1) * 11);
        assert_eq!(completed[i]["data"]["message_id"], rounds[i]["message_id"]);
        if i > 0 {
            assert_eq!(
                rounds[i - 1]["metadata"]["work_timer"]["finished_at"],
                meta["work_timer"]["started_at"]
            );
        }
    }
}
