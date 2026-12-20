use super::*;
use axum::{Router, routing::post};
use tokio::time::{sleep, timeout};

#[tokio::test]
async fn asta_plan_child_and_followup_bypass_saturated_slots() {
    let fixture = Fixture::new();
    let children = &fixture.children;
    let parent = &fixture.parent;
    let slots = children.assistant_slots(&parent.conversation_id).unwrap();
    let held = slots.clone().acquire_many_owned(50).await.unwrap();
    let app = Router::new().route("/chat/completions", post(|| async {
        ([("content-type","text/event-stream")], "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"done\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let model = ModelConfig::fixed(
        format!("http://{}/chat/completions", listener.local_addr().unwrap()),
        None,
        "fixture".into(),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    fixture.create(&model, 0, None);
    let launch = Create {
        model: &model,
        access: ParentAccess {
            limited: false,
            direct: false,
            unrestricted: true,
        },
        owner: "host",
        remote: None,
        execution_root: None,
        reasoning_effort: None,
        metadata: &json!({"asta":true,"asta_schedule":{"schedule_id":"plan","run_id":"one","message":"inspect"}}),
        authorize_worktree: &|_, _| Err("unexpected worktree".into()),
        args: &json!({"name":"scheduled","summary":"fixture","task":"inspect","intelligence":"same","access_level":"workspace_readonly","browser_enabled":false}),
    };
    children.create(parent, launch).unwrap();
    let status = |name: &str| {
        children.status(parent, &json!({"names":[name]})).unwrap()["results"][0].clone()
    };
    let settings = json!({"access_level":"workspace_readonly","browser_enabled":false});
    assert!(
        children
            .plan_child(parent, "plan", "two", &settings)
            .is_err()
    );
    for round in 1..=3 {
        if round == 2 {
            children
                .send(
                    parent,
                    &json!({"name":"scheduled","message":"ordinary follow-up"}),
                )
                .unwrap();
        } else if round == 3 {
            children
                .send_schedule(
                    parent,
                    &json!({"name":"scheduled","message":"next"}),
                    &json!({"schedule_id":"plan","run_id":"two","message":"next"}),
                )
                .unwrap();
        }
        timeout(Duration::from_secs(5), async {
            while status("scheduled")["status"] != "idle" {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(status("scheduled")["round_id"], round);
        assert_eq!(status("scheduled")["end_reason"], "completed");
        assert_eq!(status("scheduled")["waiting_for_slot"], false);
        assert_eq!(status("child-0")["waiting_for_slot"], true);
        assert_eq!(slots.available_permits(), 0);
    }
    let mut changed = settings.clone();
    changed["browser_enabled"] = json!(true);
    assert_eq!(
        children
            .plan_child(parent, "plan", "three", &changed)
            .unwrap(),
        None
    );
    assert_eq!(
        children
            .plan_child(parent, "other", "three", &settings)
            .unwrap(),
        None
    );
    let restored = SubAgents::new(&fixture.data, fixture.runtime.clone())
        .with_catalog(fixture.catalog.clone(), Some(model.clone()));
    assert_eq!(
        restored
            .plan_child(parent, "plan", "three", &settings)
            .unwrap()
            .as_deref(),
        Some("scheduled")
    );
    drop(held);
    timeout(Duration::from_secs(5), async {
        while status("child-0")["status"] != "idle" {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(slots.available_permits(), 50);
    let mut doc = restored.registry.parent_document(&parent.conversation_id).unwrap();
    let binding = &mut doc["states"][&parent.conversation_id]["plan_children"]["plan"];
    let id = binding.as_str().unwrap().to_owned();
    *binding = json!("missing");
    restored.registry.store(&doc, None).unwrap();
    assert!(
        restored
            .plan_child(parent, "plan", "next", &settings)
            .unwrap()
            .is_none()
    );
    // A pre-upgrade instance has no explicit binding yet.
    doc["states"][&parent.conversation_id]["plan_children"] = json!({});
    restored.registry.store(&doc, None).unwrap();
    assert!(
        restored
            .plan_child(parent, "plan", "next", &settings)
            .unwrap()
            .is_some()
    );
    let db = restored.registry.connect(true).unwrap().unwrap();
    db.execute("UPDATE child_task SET context='[]' WHERE id=?", [&id])
        .unwrap();
    assert!(
        restored
            .plan_child(parent, "plan", "next", &settings)
            .unwrap()
            .is_none()
    );
    server.abort();
}
