use super::{Asta, Fixture, RunState, Runtime, ScheduleInvocation, request, state};
use crate::sub_agents::SubAgents;
use axum::{Router, routing::post};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::time::{sleep, timeout};

struct Harness {
    service: Asta,
    children: SubAgents,
    requests: Arc<Mutex<Vec<Value>>>,
    server: tokio::task::JoinHandle<()>,
    _fixture: Fixture,
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Harness {
    async fn new() -> Self {
        let fixture = Fixture::new();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let received = requests.clone();
        let app = Router::new().route("/chat/completions", post(move |axum::Json(body): axum::Json<Value>| {
            let mut log = received.lock().unwrap();
            log.push(body);
            let output = format!("reply-{}", log.len());
            async move {
                let part = json!({"choices":[{"index":0,"delta":{"content":output},"finish_reason":null}]});
                let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]});
                ([("content-type","text/event-stream")],format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        state::save(
            &fixture.root.join("config/custom_models.json"),
            &json!({"models":[
                {"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"}
            ]}),
        )
        .unwrap();
        let runtime = Runtime::open(&fixture.data).unwrap();
        let children =
            SubAgents::new(&fixture.data, runtime.clone()).with_catalog(fixture.catalog(), None);
        let service = fixture.service(runtime.with_sub_agents(children.clone()));
        service
            .configure(&json!({"enabled":true,"model":"fixture","sub_agent_model_low":"fixture"}))
            .unwrap();
        let mut saved = service.state().unwrap();
        saved.welcomed = true;
        service.persist(&saved).unwrap();
        drop(saved);
        Self {
            service,
            children,
            requests,
            server,
            _fixture: fixture,
        }
    }

    async fn wait(&self, name: Option<&str>) {
        timeout(Duration::from_secs(8), async {
            loop {
                if let Some(name) = name {
                    let snapshot = self
                        .children
                        .status(
                            &self.service.child_parent().unwrap(),
                            &json!({"names":[name]}),
                        )
                        .unwrap();
                    if snapshot["results"][0]["status"] == "idle" {
                        break;
                    }
                } else if self.service.snapshot().unwrap()["running"] == false {
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    async fn run(&self, plan: &ScheduleInvocation) -> String {
        self.service.start_plan(plan).unwrap();
        let receipt: Value =
            state::load(&self.service.plan_run_path(&plan.run_id).unwrap()).unwrap();
        let name = receipt["child_name"].as_str().unwrap();
        self.wait(Some(name)).await;
        let result = self.service.observe_plan(plan).unwrap();
        assert!(
            matches!(result.state, RunState::Success),
            "{:?}",
            result.reason
        );
        name.to_owned()
    }
}

fn child_plan() -> ScheduleInvocation {
    let mut plan = request();
    plan.definition["executor"] = json!("sub_agent");
    plan.definition["sub_agent"] = json!({"workspace_id":"default", "access_level":"workspace_readonly", "browser_enabled":false});
    plan
}

fn wire_times(messages: &[Value]) -> usize {
    messages.iter().filter(|m| m["role"] == "user" && m["content"].as_str().is_some_and(|s| s.starts_with("<astrion_notice source=\"current_time\">\n[系统通知|current_time]\n") && s.ends_with("\n</astrion_notice>"))).count()
}

fn times(messages: &[Value]) -> usize {
    messages
        .iter()
        .filter(|m| {
            m["content"]
                .as_str()
                .is_some_and(|s| s.starts_with("[系统通知|current_time]\n") || s.starts_with("<astrion_notice source=\"current_time\">\n[系统通知|current_time]\n"))
        })
        .count()
}

#[tokio::test]
async fn asta_plan_reuse_scope_new_policy_and_receipt_recovery() {
    let h = Harness::new().await;
    let mut plan = child_plan();
    let first = h.run(&plan).await;
    plan.run_id = "second".into();
    plan.definition["revision"] = json!(15);
    plan.definition["message"] = json!("updated <instruction> & task");
    assert_eq!(h.run(&plan).await, first);
    h.children
        .send(
            &h.service.child_parent().unwrap(),
            &json!({"name":first,"message":"follow up"}),
        )
        .unwrap();
    h.wait(Some(&first)).await;
    assert_eq!(
        h.service.observe_plan(&plan).unwrap().summary.as_deref(),
        Some("reply-2")
    );
    let reports = h
        .children
        .pending_notices(&h.service.child_parent().unwrap())
        .unwrap();
    assert!(reports[1].contains("<asta_schedule "));
    assert!(!reports[2].contains("<asta_schedule "));
    plan.run_id = "scope-change".into();
    plan.definition["sub_agent"]["access_level"] = json!("workspace_write");
    let second = h.run(&plan).await;
    assert_ne!(first, second);
    plan.run_id = "new-instance".into();
    plan.definition["sub_agent"]["reuse_policy"] = json!("new");
    let third = h.run(&plan).await;
    assert_ne!(second, third);
    let path = h.service.plan_run_path(&plan.run_id).unwrap();
    let mut receipt: Value = state::load(&path).unwrap();
    receipt["state"] = json!("starting");
    state::save(&path, &receipt).unwrap();
    assert_eq!(h.run(&plan).await, third);
    plan.run_id = "another-new".into();
    let fourth = h.run(&plan).await;
    assert_ne!(third, fourth);
    let parent = h.service.child_parent().unwrap();
    let status = h.children.status(&parent, &json!({})).unwrap();
    let rows = status["results"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| r["status"] == "idle"));
    h.children
        .stop_named(&parent, &json!({"name":fourth}), true)
        .unwrap();
    plan.run_id = "after-termination".into();
    plan.definition["sub_agent"]["reuse_policy"] = json!("reuse");
    assert_ne!(h.run(&plan).await, fourth);
    let requests = h.requests.lock().unwrap();
    assert_eq!(requests.len(), 7);
    assert!(requests[1]["messages"].as_array().unwrap().iter().any(|row| {
        row["role"] == "user" && row["content"] == "<delegated_task source=\"delegated_task\">\nupdated &lt;instruction&gt; &amp; task\n</delegated_task>"
    }));
    for (i, body) in requests.iter().enumerate() {
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(wire_times(messages), if i == 1 || i == 2 { 2 } else { 1 });
        assert_eq!(wire_times(&messages[messages.len() - 2..]), usize::from(i != 2));
    }
}

#[tokio::test]
async fn asta_plan_report_gets_time_via_both_delivery_paths() {
    let h = Harness::new().await;
    let mut plan = child_plan();
    h.service
        .accept_user(&json!({"message_id":"hello","message":"hello"}))
        .unwrap();
    h.service.flush().unwrap();
    h.wait(None).await;
    h.run(&plan).await;
    h.service.flush().unwrap();
    h.wait(None).await;
    plan.run_id = "next".into();
    h.run(&plan).await;
    // Bypass the inbox poller to exercise the running task's direct drain.
    let workspace = h.service.ensure_workspace().unwrap();
    let saved = h.service.state().unwrap().clone();
    let model = h.service.model_for(&saved.settings).unwrap();
    h.service
        .0
        .runtime
        .deliver_asta(
            &workspace,
            &saved,
            &json!({"id":"another","source":"avatar_poke","content":"poke"}),
            model,
        )
        .unwrap();
    h.wait(None).await;
    let history = h
        .service
        .0
        .runtime
        .session_history("asta", &saved.conversation_id)
        .unwrap();
    let rows = history["conversation"]["messages"].as_array().unwrap();
    let reports: Vec<_> = rows
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            m["content"]
                .as_str()
                .is_some_and(|text| text.contains("<asta_schedule "))
        })
        .collect();
    assert_eq!(reports.len(), 2);
    assert_eq!(times(rows), 2);
    for (at, _) in reports {
        assert_eq!(rows[at - 1]["metadata"]["source"], "current_time");
    }
    let log = h.requests.lock().unwrap();
    assert_eq!(times(log[0]["messages"].as_array().unwrap()), 0);
    assert_eq!(
        times(log.last().unwrap()["messages"].as_array().unwrap()),
        2
    );
}

#[tokio::test]
async fn asta_time_notice_idle_and_queued_inputs_once_only() {
    let h = Harness::new().await;
    let service = &h.service;
    service.start_plan(&request()).unwrap();
    service.flush().unwrap();
    // Current-thread runtime: the first request cannot finish until we yield.
    for (i, source) in ["dream", "workspace_task", "sub_agent", "avatar_poke"]
        .iter()
        .enumerate()
    {
        service.queue(&json!({"id":format!("event-{i}"),"source":source,"created_at":1234.0+i as f64,"content":format!("event {source}")})).unwrap();
    }
    service.flush().unwrap();
    h.wait(None).await;
    service.flush().unwrap();
    h.wait(None).await;
    let history = service
        .0
        .runtime
        .session_history("asta", &service.state().unwrap().conversation_id)
        .unwrap();
    let rows = history["conversation"]["messages"].as_array().unwrap();
    assert_eq!(times(rows), 3);
    for source in [
        "schedule",
        "dream",
        "workspace_task",
        "sub_agent",
        "avatar_poke",
    ] {
        let at = rows
            .iter()
            .position(|r| r["metadata"]["source"] == source)
            .unwrap();
        assert_eq!(
            rows[at - 1]["metadata"]["source"] == "current_time",
            matches!(source, "schedule" | "dream" | "workspace_task")
        );
    }
    for time in rows
        .iter()
        .filter(|m| m["metadata"]["source"] == "current_time")
    {
        assert_eq!(time["metadata"]["starts_work"], false);
        assert_eq!(time["metadata"]["visibility"], "hidden");
        assert!(time["content"].as_str().unwrap().contains("星期"));
        assert!(!time["content"].as_str().unwrap().contains("1970-"));
    }
    assert_eq!(
        times(
            h.requests.lock().unwrap().last().unwrap()["messages"]
                .as_array()
                .unwrap()
        ),
        3
    );
    assert!(
        service.history(None, 20).unwrap()["messages"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}
