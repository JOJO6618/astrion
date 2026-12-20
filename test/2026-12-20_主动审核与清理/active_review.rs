// Included by workflow_contract.rs to reuse its scoped browser and SSE fixtures.
mod active_runtime {
    use super::*;
    use crate::{
        approval::ApprovalPrincipal,
        catalog::CatalogSource,
        runtime::{ModelConfig, Runtime, WorkflowRuntime, resolve_task_approval_settings},
        workspace_catalog::RegisteredWorkspace,
    };

    #[derive(Default)]
    struct Recorder(Mutex<Vec<Value>>);

    async fn respond(
        State(log): State<Arc<Recorder>>,
        Json(body): Json<Value>,
    ) -> impl IntoResponse {
        let model = body["model"].as_str().unwrap().to_owned();
        let mut log = log.0.lock().unwrap();
        log.push(body);
        let round = log.iter().filter(|r| r["model"] == model).count();
        match (model.as_str(), round) {
            ("flow-main", 1) => tool_stream(
                "stage",
                "report_workflow_stage",
                json!({"summary":"verify"}),
            ),
            ("flow-main", 2) => tool_stream(
                "branch",
                "choose_workflow_branch",
                json!({"target_node_id":"finish"}),
            ),
            ("audit", 1) => {
                tool_stream("probe", "run_command", json!({"command":"cat marker.txt"}))
            }
            ("audit", 2)
                if log.last().unwrap()["tools"]
                    .to_string()
                    .contains("report_goal_status") =>
            {
                tool_stream(
                    "done",
                    "report_goal_status",
                    json!({"status":"done","message":"checked"}),
                )
            }
            ("audit", 2) => tool_stream(
                "pass",
                "report_workflow_review",
                json!({"decision":"pass","message":"checked"}),
            ),
            _ => stream(json!({"role":"assistant","content":"finished"}), "stop"),
        }
    }

    async fn exercise(goal: bool, native: bool) {
        let temp = Temp::new();
        let registry = registry(&temp.0);
        let data = temp.0.join("data");
        let config = temp.0.join("config");
        let root = temp.0.join("ws");
        for dir in [&data, &config, &root] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(root.join("marker.txt"), "EVIDENCE_IN_SELECTED_WORKSPACE").unwrap();
        let log = Arc::new(Recorder::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/chat/completions", post(respond))
            .with_state(log.clone());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        fs::write(config.join("custom_models.json"), json!([{"model_name":"fixture-review","model_id":"audit","url":url,"apikey":"local-test-key"}]).to_string()).unwrap();
        let reviewer = json!({"model":"fixture-review","max_rounds":2});
        fs::write(data.join("personalization.json"), json!({"goal_review_mode":"active","review_agents":{"goal_review":reviewer,"workflow_review":reviewer}}).to_string()).unwrap();
        let catalog = CatalogSource::with_paths(&temp.0, &config, &data);
        let model = ModelConfig::fixed(
            format!("{url}/chat/completions"),
            None,
            if goal { "goal-main" } else { "flow-main" }.into(),
        );
        let runtime = Runtime::open(&data)
            .unwrap()
            .with_workflow(WorkflowRuntime::new(
                registry.clone(),
                &data,
                catalog.clone(),
                Some(model.clone()),
            ))
            .with_goal_reviewer(catalog.clone(), &config);
        runtime.bind_workspace("ws", &root).unwrap();
        if native {
            runtime.configure_host_processes(&config).unwrap();
        }
        let result = if goal {
            let ws = RegisteredWorkspace {
                id: "ws".into(),
                label: "ws".into(),
                path: root.canonicalize().unwrap(),
            };
            let settings = resolve_task_approval_settings(
                ApprovalPrincipal::new("host", "ws").unwrap(),
                &catalog,
            )
            .unwrap();
            runtime
                .create_task_scoped_with_receipt(
                    &ws,
                    &json!({"message":"test goal","goal_action":"start"}),
                    model,
                    settings,
                    None,
                    None,
                )
                .unwrap()["data"]
                .clone()
        } else {
            registry
                .put_response("case", json!({"workflow":test_definition("active")}))
                .unwrap();
            let router = browser_scoped_router(registry, runtime.clone());
            let response = router
                .oneshot(browser_request(
                    "POST",
                    "/api/workflow/activate",
                    Some("ws"),
                    json!({"name":"case"}),
                ))
                .await
                .unwrap();
            response_data(response).await.1
        };
        let id = result["task_id"].as_str().expect("task admitted");
        let task = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            loop {
                let snapshot = runtime.poll_task("ws", id, 0).unwrap();
                if snapshot["data"]["status"] != "running" {
                    break snapshot;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        server.abort();
        let events = task["data"]["events"].as_array().unwrap();
        assert_eq!(task["data"]["status"], "succeeded", "{task}");
        assert!(!events.iter().any(|e| e["type"] == "auto_approval_progress"));
        let log = log.0.lock().unwrap();
        let audit = log
            .iter()
            .filter(|r| r["model"] == "audit")
            .collect::<Vec<_>>();
        assert_eq!(audit.len(), 2, "{events:?}");
        assert_eq!(audit[0]["tools"][0]["function"]["name"], "run_command");
        let tool = audit[1]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["tool_call_id"] == "probe")
            .unwrap();
        // The production model adapter formats process replies as plain text.
        let value = tool["content"].as_str().unwrap();
        if native {
            assert!(
                value.starts_with("OK") && value.contains("EVIDENCE_IN_SELECTED_WORKSPACE"),
                "{value}"
            );
        } else {
            // An unconfigured process service must never execute outside the sandbox.
            assert!(
                value.starts_with("ERROR") && !value.contains("EVIDENCE_IN_SELECTED_WORKSPACE"),
                "{value}"
            );
        }
        assert!(
            events.iter().any(|e| if goal {
                e["type"] == "goal_completed"
            } else {
                e["data"]["event"] == "workflow_completed"
            }),
            "{events:?}"
        );
    }

    #[tokio::test]
    async fn active_goal_round_trip() {
        exercise(true, false).await;
    }
    #[tokio::test]
    async fn active_browser_workflow_round_trip() {
        exercise(false, false).await;
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    #[ignore = "requires native Seatbelt outside a nested sandbox"]
    async fn native_review_readback() {
        exercise(true, true).await;
        exercise(false, true).await;
    }
}
