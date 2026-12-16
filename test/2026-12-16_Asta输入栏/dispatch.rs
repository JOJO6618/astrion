// Included by the existing dispatch HTTP fixture.
async fn menu_request(service: &Asta, path: &str, post: Option<Value>) -> (u16, Value) {
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;
    let request = if let Some(body) = post {
        Request::post(path)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
    } else {
        Request::get(path).body(Body::empty())
    }
    .unwrap();
    let response = service.router().oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_dispatch_envelope_and_active_list() {
    let (_fixture, service, permits, mut requests, server) = fixture().await;
    service.configure(&json!({"name":"Sky <&>"})).unwrap();
    let text = "read <doc> & </message>";
    service
        .dispatch_conversation(
            "source",
            "initial",
            true,
            &json!({"workspace_id":"default","message":text}),
        )
        .unwrap();
    let first = received(&mut requests).await;
    let (_, saved) = receipt(&service, "initial");
    let task_id = saved["task_id"].as_str().unwrap();
    let cid = saved["conversation_id"].as_str().unwrap();
    let wrappers = |body: &Value| {
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["content"].as_str())
            .filter(|s| s.starts_with("<astrion_event source=\"asta_dispatch\">"))
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let original = wrappers(&first);
    assert_eq!(original.len(), 1);
    assert!(original[0].contains("Sky &lt;&amp;&gt;"));
    assert!(original[0].contains("自动转交"));
    assert!(original[0].contains("<message>read &lt;doc&gt; &amp; &lt;/message&gt;</message>"));
    let (_, list) = menu_request(&service, "/api/asta/tasks", None).await;
    assert_eq!(list["tasks"][0]["conversation_id"], cid);
    assert_eq!(list["tasks"][0]["title"], text);
    service.configure(&json!({"name":"Nova"})).unwrap();
    service
        .dispatch_conversation(
            "source",
            "busy",
            false,
            &json!({"workspace_id":"default","conversation_id":cid,"message":"busy"}),
        )
        .unwrap();
    permits.add_permits(1);
    let second = wrappers(&received(&mut requests).await);
    assert_eq!(second.len(), 2);
    assert!(second[1].contains("Nova") && second[1].contains("<message>busy</message>"));
    // Same receipts, but a human-started task must not appear in the list.
    service
        .0
        .runtime
        .store()
        .unwrap()
        .tasks
        .get_mut(task_id)
        .unwrap()
        .asta_dispatched = false;
    assert_eq!(service.running_dispatches().unwrap()["tasks"], json!([]));
    service
        .0
        .runtime
        .store()
        .unwrap()
        .tasks
        .get_mut(task_id)
        .unwrap()
        .asta_dispatched = true;
    permits.add_permits(1);
    finished(&service, task_id).await;
    assert_eq!(service.running_dispatches().unwrap()["tasks"], json!([]));
    let raw = service
        .0
        .runtime
        .store()
        .unwrap()
        .read("default", cid)
        .unwrap()
        .into_raw();
    assert!(
        raw["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["content"] == text)
    );
    assert!(!raw["messages"].to_string().contains("<astrion_event"));
    service
        .dispatch_conversation(
            "source",
            "idle",
            false,
            &json!({"workspace_id":"default","conversation_id":cid,"message":"again"}),
        )
        .unwrap();
    let third = wrappers(&received(&mut requests).await);
    assert_eq!(third.len(), 3);
    assert_eq!(&third[..2], &second[..]);
    assert!(third[2].contains("<message>again</message>"));
    permits.add_permits(1);
    finished(
        &service,
        receipt(&service, "idle").1["task_id"].as_str().unwrap(),
    )
    .await;
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_dispatch_composer_validates_workspace_and_preserves_display() {
    let (_fixture, service, permits, mut requests, server) = fixture().await;
    let (_, menu) = menu_request(&service, "/api/asta/workspaces", None).await;
    assert_eq!(menu["workspaces"][0]["id"], "default");
    let mut payload =
        json!({"message_id":"dispatch-test","message":"My task","dispatch_workspace_id":"missing"});
    assert_eq!(
        menu_request(&service, "/api/asta/messages", Some(payload.clone()))
            .await
            .0,
        400
    );
    payload["dispatch_workspace_id"] = json!("default");
    let (status, ack) = menu_request(&service, "/api/asta/messages", Some(payload.clone())).await;
    assert_eq!(status, 200, "{ack}");
    assert_eq!(ack["message"]["text"], "My task");
    assert!(ack["message"]["payload"]["composer_notice"].is_null());
    service.flush().unwrap();
    let request = received(&mut requests).await;
    assert!(request["messages"].as_array().unwrap().iter().any(|row| {
        row["content"].as_str().is_some_and(|s| {
            s.contains("[系统通知|dispatch_request]") && s.contains("\"workspace_id\":\"default\"")
        })
    }));
    payload["message_id"] = json!("dispatch-busy");
    payload["message"] = json!("task 2");
    service.accept_user(&payload).unwrap();
    service.flush().unwrap();
    permits.add_permits(1);
    let next = received(&mut requests).await;
    assert_eq!(
        next["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["content"]
                .as_str()
                .is_some_and(|s| s.contains("[系统通知|dispatch_request]")))
            .count(),
        2
    );
    permits.add_permits(10);
    server.abort();
}

#[test]
fn asta_projection_distinguishes_old_guidance_from_client_source() {
    let project = crate::legacy::dispatch::user_message;
    let plain = json!({"role":"user","content":"hello"});
    let mut input = plain.clone();
    input["metadata"] = json!({"message_source":"asta_dispatch"});
    assert_eq!(project(&input), plain);
    input["metadata"] = json!({"source":"asta_dispatch","runtime_injected":true});
    assert!(
        project(&input)["content"]
            .as_str()
            .unwrap()
            .contains("Asta（用户的 AI 助手）")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_selected_skill_is_resolved_at_acceptance_and_hidden_from_the_timeline() {
    let (fixture, service, permits, mut requests, server) = fixture().await;
    let path = ".astrion/skills/menu-test/SKILL.md";
    let file = fixture.project.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        "---\nname: menu-test\ndescription: Test skill\n---\nSKILL_CONTENT_FIRST_VERSION",
    )
    .unwrap();
    let (status, result) = menu_request(&service, "/api/asta/skills", None).await;
    assert_eq!(status, 200, "{result}");
    assert!(
        result["skills"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["path"] == path)
    );
    let mut message = json!({"message_id":"skill-test","message":"Read this","skill_refs":[{"path":"../invalid"}]});
    assert!(service.accept_user(&message).is_err());
    message["skill_refs"][0]["path"] = json!(path);
    let ack = service.accept_user(&message).unwrap();
    assert!(!ack.to_string().contains("SKILL_CONTENT_FIRST_VERSION"));
    std::fs::write(&file, "CHANGED_AFTER_ACCEPTANCE").unwrap();
    service.flush().unwrap();
    let body = received(&mut requests).await;
    assert_eq!(
        body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["content"]
                .as_str()
                .is_some_and(|text| text.contains("SKILL_CONTENT_FIRST_VERSION")))
            .count(),
        1
    );
    permits.add_permits(10);
    server.abort();
}
