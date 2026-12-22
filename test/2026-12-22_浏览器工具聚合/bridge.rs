use super::*;
use crate::{
    approval::ApprovalPrincipal,
    catalog::CatalogSource,
    runtime::{
        resolve_task_approval_settings,
        store::{Task, TaskStart},
    },
};
use axum::{Json, Router, routing::post};
use tokio::sync::mpsc;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn browser_use_stable_menu_permission_and_screenshot() {
    let root = std::env::temp_dir().join(format!("browser-use-{}", Uuid::new_v4()));
    let workspace = root.join("workspace");
    let data = root.join("data");
    std::fs::create_dir_all(&workspace).unwrap();
    let runtime = Runtime::open(&data).unwrap();
    runtime.bind_workspace("ws", &workspace).unwrap();
    let session = runtime.create_session("ws", &json!({})).unwrap();
    let cid = session["conversation_id"].as_str().unwrap();
    assert!(runtime.browser_schemas().is_empty());
    let (tx, mut rx) = mpsc::unbounded_channel();
    let router=Router::new().route("/browser/call",post(move |Json(body):Json<Value>|{
        let tx=tx.clone();
        async move {
            let reply=match body["op"].as_str().unwrap(){
                "site"=>json!({"success":true,"site":"example.com","url":"https://example.com"}),
                "take_screenshot"=>json!({"success":true,"image_base64":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII="}),
                "tabs"=>json!({"success":true,"tabs":[]}),
                op=>panic!("unexpected op {op}")
            };
            tx.send(body).unwrap(); Json(reply)
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bridge = DesktopBrowser {
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        port: listener.local_addr().unwrap().port(),
        token: HeaderValue::from_static("fixture"),
    };
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    runtime.configure_desktop_browser(Some(bridge)).unwrap();
    let schemas = runtime.browser_schemas();
    assert_eq!(schemas, Runtime::remote_browser_schemas());
    let asta = crate::runtime::asta::tools::profile(&runtime);
    assert_eq!(
        asta.iter()
            .filter(|s| s["function"]["name"]
                .as_str()
                .unwrap()
                .starts_with("browser_"))
            .collect::<Vec<_>>(),
        vec![&schemas[0]]
    );
    runtime
        .store()
        .unwrap()
        .update_agent_metadata("ws", cid, |meta| {
            meta["frozen_system_prompt"] = json!("frozen");
            meta["browser_tools_enabled"] = json!(false);
        })
        .unwrap();
    // An idle toggle must notify on the next turn without rewriting frozen text.
    runtime.change_browser_tools("ws", cid, true).unwrap();
    let start = TaskStart {
        id: "task".into(),
        message: "fixture".into(),
        created_at: now(),
        model_key: None,
        message_source: None,
    };
    let mut task = Task::new(start, "ws", cid.into(), tokio::sync::oneshot::channel().0);
    let source = CatalogSource::with_paths(&root, &root.join("deploy"), &data);
    let mut approval =
        resolve_task_approval_settings(ApprovalPrincipal::new("host", "ws").unwrap(), &source)
            .unwrap();
    approval.apply_conversation_modes(&json!({"permission_mode":"readonly"}));
    task.approval = Some(approval);
    runtime.store().unwrap().tasks.insert("task".into(), task);
    assert!(runtime.apply_browser_settings("task").unwrap().is_some());
    assert!(runtime.apply_browser_settings("task").unwrap().is_none());
    let run = |action: &'static str, args: Value| {
        let (name, params) = protocol::resolve_declared(
            &schemas,
            &json!({"intent":"test","action":action,"arguments":args}),
        )
        .unwrap();
        runtime.execute_browser_tool("task", action, name, params, &[])
    };
    assert_eq!(
        run("tabs", json!({"action":"list"})).await.unwrap()["success"],
        true
    );
    let payload = rx.try_recv().unwrap();
    assert_eq!(payload["args"], json!({"action":"list"}));
    assert_eq!(payload["identity"]["conversation_id"], cid);
    for (action, args) in [
        ("click", json!({"target":"e4","element":"test"})),
        ("evaluate", json!({"function":"() => 1"})),
        ("fill_saved_login", json!({"password_target":"e3"})),
    ] {
        assert_eq!(run(action, args).await.unwrap()["code"], "readonly_denied");
        assert_eq!(rx.try_recv().unwrap()["op"], "site");
        assert!(rx.try_recv().is_err());
    }
    let result = run("take_screenshot", json!({})).await.unwrap();
    assert!(result.get("image_base64").is_none());
    let image = runtime
        .browser_screenshot(
            "task",
            Path::new(result["screenshot_path"].as_str().unwrap()),
        )
        .unwrap();
    assert!(
        image["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(rx.try_recv().unwrap()["op"], "site");
    assert_eq!(rx.try_recv().unwrap()["op"], "take_screenshot");
    runtime.change_browser_tools("ws", cid, false).unwrap();
    assert_eq!(
        run("tabs", json!({"action":"list"})).await.unwrap()["code"],
        "browser_disabled"
    );
    assert!(runtime.apply_browser_settings("task").unwrap().is_some());
    assert!(runtime.apply_browser_settings("task").unwrap().is_none());
    assert_eq!(
        run("snapshot", json!({})).await.unwrap()["code"],
        "browser_disabled"
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(schemas, runtime.browser_schemas());
    assert_eq!(
        runtime.store().unwrap().header("ws", cid).unwrap().0["metadata"]["frozen_system_prompt"],
        "frozen"
    );
    server.abort();
    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
}
