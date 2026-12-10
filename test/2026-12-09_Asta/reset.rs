use super::*;
use super::super::reset::ResetKind;
use axum::{Json, Router, routing::post};
use crate::schedules::{RuntimeScheduleAdapter, ScheduleService, WorkspaceOption};
use std::time::Duration;

#[tokio::test]
async fn asta_reset_preserves_frozen_prompt_until_full_reset_and_reopens_with_welcome() {
    let fixture = Fixture::new();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let captured = requests.clone();
    let app = Router::new().route("/chat/completions", post(move |Json(body): Json<Value>| {
        let captured = captured.clone();
        async move {
            let turn = body["messages"].as_array().unwrap().last().unwrap()["content"].clone();
            let index = {
                let mut requests = captured.lock().unwrap();
                requests.push(body);
                requests.len()
            };
            if turn == "old running instruction" {
                std::future::pending::<()>().await;
            }
            let call = json!({"index":0,"id":format!("reset-test-{index}"),"type":"function","function":{
                "name":"send_message_to_user","arguments":json!({"intent":"reply","type":"text","text":format!("visible reply {index}"),"end_turn":true}).to_string()
            }});
            let part = json!({"choices":[{"index":0,"delta":{"tool_calls":[call]},"finish_reason":null}]});
            let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]});
            ([("content-type", "text/event-stream")], format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
    state::save(&fixture.root.join("config/custom_models.json"), &json!({"models":[{"model_name":"fixture","model_id":"fixture","url":url,"apikey":"synthetic"}]})).unwrap();
    let preferences_path = fixture.data.join("personalization.json");
    let preferences = json!({"enabled":true,"self_identify":"Regular agent","user_name":"Test user","reply_language":"en-US","default_model":"fixture"});
    state::save(&preferences_path, &preferences).unwrap();
    let runtime = Runtime::open(&fixture.data).unwrap();
    let service = fixture.service(runtime.clone());
    let adapter = RuntimeScheduleAdapter::new(runtime.clone(), WorkspaceOption { id: "default".into(), label: "Default".into() }, &fixture.project, fixture.catalog(), None).unwrap();
    let schedules = ScheduleService::open(&fixture.data, Arc::new(adapter)).unwrap();
    runtime.set_schedule_service(&schedules);
    service.configure(&json!({"enabled":true,"model":"fixture","sub_agent_model_low":"fixture","notifications":false,"name":"Independent Asta name","appearance":{"material":"clay"}})).unwrap();
    let original = service.state().unwrap().conversation_id.clone();
    service.flush().unwrap();
    wait_for(&service, &requests, 1, false).await;
    assert!(service.state().unwrap().welcomed);
    let initial_system = requests.lock().unwrap()[0]["messages"][0].clone();
    let memory = service.0.root.join("memory/MEMORY.md");
    std::fs::write(&memory, "Private memory written after initial prompt").unwrap();
    service.accept_user(&json!({"message_id":"old-running","message":"old running instruction"})).unwrap();
    service.flush().unwrap();
    wait_for(&service, &requests, 2, true).await;
    service.accept_user(&json!({"message_id":"old-queued","message":"old queued instruction"})).unwrap();
    service.0.timeline.put("old-question", json!({"role":"assistant","type":"card","status":"sent","card":{"type":"ask_user","options":["old answer"]}})).unwrap();
    let cleared = run_reset(&service, ResetKind::Context, original.clone()).await;
    assert_eq!(cleared["conversation_id"], original);
    assert_eq!(cleared["settings"]["enabled"], true);
    assert_eq!(cleared["running"], false);
    assert_eq!(cleared["welcomed"], true);
    let rows = service.history(None, 20).unwrap()["messages"].as_array().unwrap().clone();
    assert_eq!(rows.last().unwrap()["type"], "context_reset");
    assert!(rows.iter().any(|row| row["id"] == "old-running"));
    assert!(rows.iter().any(|row| row["id"] == "old-queued"));
    assert!(service.answer_card("old-question", 0).is_err());
    assert!(memory.is_file());
    assert!(runtime.session_history("asta", &original).unwrap()["conversation"]["messages"].as_array().unwrap().is_empty());
    service.flush().unwrap();
    assert_eq!(requests.lock().unwrap().len(), 2);
    service.accept_user(&json!({"message_id":"new-turn","message":"new turn after clearing"})).unwrap();
    service.flush().unwrap();
    wait_for(&service, &requests, 3, false).await;
    {
        let captured = requests.lock().unwrap();
        let messages = captured[2]["messages"].as_array().unwrap();
        assert_eq!(messages, &[initial_system, json!({"role":"user","content":"new turn after clearing"})]);
    }

    let plan = |executor, child| {
        let mut body = json!({"executor":executor,"enabled":true,"message":"test plan","schedule":{"type":"daily","timezone":"UTC","times":["23:59"]}});
        if let Some(child) = child { body["sub_agent"] = child; }
        schedules.submit_asta(&body, &Value::Null, false, &original, "test.yml").unwrap()["definition"]["id"].as_str().unwrap().to_owned()
    };
    let main_plan = plan("asta", None);
    let child_plan = plan("sub_agent", Some(json!({"workspace_id":"default","access_level":"workspace_readonly","browser_enabled":false})));
    let owner = schedules.acquire_owner().unwrap();
    schedules.manage(&main_plan, "run", None, None, Some("old-active")).unwrap();
    owner.tick(jiff::Timestamp::now()).unwrap();
    schedules.manage(&main_plan, "run", None, None, Some("old-queued")).unwrap();
    assert_eq!(schedules.runs(&main_plan).unwrap().as_array().unwrap().len(), 2);
    let archive = service.0.root.join("archives/test.md");
    std::fs::write(&archive, "Old archive").unwrap();
    let reset = run_reset(&service, ResetKind::Full, original.clone()).await;
    assert_ne!(reset["conversation_id"], original);
    assert_eq!(reset["settings"]["enabled"], false);
    assert_eq!(reset["welcomed"], false);
    assert_eq!(reset["settings"]["appearance"]["material"], "gloss");
    assert_eq!(reset["settings"]["notifications"], true);
    assert_eq!(reset["name"], "Independent Asta name");
    assert_eq!(state::load::<Value>(&preferences_path).unwrap(), preferences);
    assert!(runtime.session_history("asta", &original).is_err());
    assert!(!memory.exists());
    assert!(!archive.exists());
    assert_eq!(service.history(None, 20).unwrap()["messages"], json!([]));
    for plan in [&main_plan, &child_plan] {
        assert_eq!(schedules.detail(plan).unwrap()["definition"]["enabled"], false);
    }
    let runs = schedules.runs(&main_plan).unwrap();
    assert!(runs.as_array().unwrap().iter().any(|row| row["state"] == "interrupted"));
    assert!(runs.as_array().unwrap().iter().any(|row| row["state"] == "skipped"));
    service.flush().unwrap();
    assert_eq!(requests.lock().unwrap().len(), 3);
    service.configure(&json!({"enabled":true})).unwrap();
    service.flush().unwrap();
    wait_for(&service, &requests, 4, false).await;
    assert!(service.state().unwrap().welcomed);
    assert_eq!(service.history(None, 20).unwrap()["messages"].as_array().unwrap().len(), 1);
    assert!(requests.lock().unwrap()[3]["messages"].to_string().contains("source=\\\"welcome\\\""));
    assert!(!requests.lock().unwrap()[3]["messages"].to_string().contains("new turn after clearing"));
    server.abort();
}

async fn wait_for(service: &Asta, requests: &Mutex<Vec<Value>>, count: usize, running: bool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if requests.lock().unwrap().len() >= count && service.snapshot().unwrap()["running"] == running { return; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.unwrap_or_else(|_| panic!("Expected {count} model requests, got {}. Asta: {}", requests.lock().unwrap().len(), service.snapshot().unwrap()));
}

async fn run_reset(service: &Asta, kind: ResetKind, conversation: String) -> Value {
    let service = service.clone();
    tokio::task::spawn_blocking(move || service.reset(kind, &conversation)).await.unwrap().unwrap()
}
