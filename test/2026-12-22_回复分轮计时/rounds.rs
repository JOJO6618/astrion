use super::*;

#[tokio::test]
async fn failed_main_then_child_wakeup_has_independent_timers() {
    let fixture = Fixture::new();
    let runtime = &fixture.runtime;
    let ws = "workspace";
    let session = runtime.create_session(ws, &json!({})).unwrap();
    let id = session["conversation_id"].as_str().unwrap();
    let model = ModelConfig::fixed(
        "http://127.0.0.1:9/v1/chat/completions".into(),
        None,
        "test".into(),
    );
    let mut previous = None;
    for (source, text) in [("user", "start"), ("sub_agent", "child result")] {
        let mut store = runtime.store().unwrap();
        let meta = if source == "user" {
            json!({"message_source":"user"})
        } else {
            crate::sub_agents::protocol::notice_metadata(text, "2026-12-22T12:00:00Z")
        };
        let admission = TaskAdmission {
            first_submission: None,
            exclusive_workspace: false,
            title: None,
            metadata: None,
            new_conversation_id: None,
            user_message_metadata: Some(meta),
            tools: std::sync::Arc::new(runtime.tools.clone()),
        };
        let task = runtime
            .admit_goal_task_with_notice(
                &mut store,
                ws,
                &json!({"conversation_id":id,"message":text,"message_source":source}),
                &model,
                admission,
                None,
                if source == "user" {
                    Origin::User
                } else {
                    Origin::Automatic
                },
                Default::default(),
            )
            .unwrap();
        let key = &task.task_id;
        let anchor = store.tasks[key].work_speed_message_id.clone().unwrap();
        let timer = store.tasks[key].running_timer();
        drop(store);
        let snapshot = runtime.web_snapshot(ws, id).unwrap();
        let rows = snapshot.document["messages"].as_array().unwrap();
        let row = rows.iter().find(|row| row["message_id"] == anchor).unwrap();
        assert_eq!(row["metadata"]["work_timer"], timer);
        assert_eq!(snapshot.activity.unwrap()["awaiting_work_message_id"], anchor);
        if source == "sub_agent" {
            assert_eq!(row["metadata"]["starts_work"], true);
            assert_eq!(row["metadata"]["message_source"], "multi_agent_notice");
        }
        let mut store = runtime.store().unwrap();
        if source == "user" {
            store
                .finish_with_activity(
                    key,
                    Err("network error".into()),
                    json!({"has_running_multi_agent":true}),
                )
                .unwrap();
        } else {
            store.tasks.get_mut(key).unwrap().cancel_requested = true;
            store
                .finish_with_activity(
                    key,
                    Ok(Vec::new()),
                    json!({"has_running_background_commands":true}),
                )
                .unwrap();
        }
        let activity = store.tasks[key].activity(0);
        let events = activity["events"].as_array().unwrap();
        let summary = events
            .iter()
            .find(|e| e["type"] == "work_timer_completed")
            .unwrap();
        assert_eq!(summary["data"]["message_id"], anchor);
        assert_eq!(summary["data"]["work_timer"]["status"], "completed");
        assert!(summary["data"].get("token_speed").is_none());
        assert_eq!(
            events.last().unwrap()["type"],
            if source == "user" {
                "error"
            } else {
                "task_stopped"
            }
        );
        let doc = store.read(ws, id).unwrap();
        let rows = doc.raw()["messages"].as_array().unwrap();
        let finished =
            &rows.iter().find(|m| m["message_id"] == anchor).unwrap()["metadata"]["work_timer"];
        assert_eq!(finished["started_at"], timer["started_at"]);
        assert_eq!(finished["status"], "completed");
        assert!(finished["duration_ms"].is_u64());
        if let Some((old_id, old_timer)) = previous.take() {
            assert_ne!(anchor, old_id);
            assert_eq!(
                rows.iter().find(|m| m["message_id"] == old_id).unwrap()["metadata"]["work_timer"],
                old_timer
            );
        }
        previous = Some((anchor, finished.clone()));
    }
}
