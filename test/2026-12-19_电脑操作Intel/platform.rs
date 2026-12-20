use super::{DesktopBrowser, Runtime, now};
use crate::{
    approval::ApprovalPrincipal,
    catalog::CatalogSource,
    runtime::{
        computer_use::{PLATFORM_SUPPORTED, state},
        resolve_task_approval_settings,
        store::{Task, TaskStart},
    },
};
use axum::{Json, Router, extract::Path, routing::post};
use reqwest::header::HeaderValue;
use serde_json::{Map, Value, json};
use std::{fs, time::Duration};
use tokio::{sync::mpsc, time::timeout};

#[test]
fn computer_use_target_matches_supported_desktop_cpus() {
    let target = (std::env::consts::OS, std::env::consts::ARCH);
    assert_eq!(
        PLATFORM_SUPPORTED,
        matches!(target, ("macos", "aarch64" | "x86_64") | ("windows", "x86_64"))
    );
}

// Keep the production task scope, conversation database and HTTP transport.
// Only the Electron endpoint is replaced. No desktop process or model runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn computer_use_desktop_probe_scope_call_and_release() {
    let root = std::env::temp_dir().join(format!("cu-platform-{}", uuid::Uuid::new_v4()));
    let workspace = root.join("workspace");
    let data = root.join("data");
    fs::create_dir_all(&workspace).unwrap();
    let runtime = Runtime::open(&data).unwrap();
    runtime.bind_workspace("ws", &workspace).unwrap();
    let session = runtime.create_session("ws", &json!({})).unwrap();
    let conversation = session["conversation_id"].as_str().unwrap();
    let (send, mut received) = mpsc::unbounded_channel();
    let router = Router::new().route(
        "/browser/computer/{op}",
        post(move |Path(op): Path<String>, Json(payload): Json<Value>| {
            let send = send.clone();
            async move {
                let response = match op.as_str() {
                    "probe" => json!({"enabled":false}),
                    "call" => json!({"success":false, "code":"computer_disabled"}),
                    _ => json!({"success":true}),
                };
                send.send((op, payload)).unwrap();
                Json(response)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bridge = DesktopBrowser {
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        port: listener.local_addr().unwrap().port(),
        token: HeaderValue::from_static("fixture"),
    };
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let start = TaskStart {
        id: "task".into(),
        message: "fixture".into(),
        created_at: now(),
        model_key: None,
        message_source: None,
    };
    let mut task = Task::new(
        start,
        "ws",
        conversation.into(),
        tokio::sync::oneshot::channel().0,
    );
    let source = CatalogSource::with_paths(&root, &root.join("deploy"), &data);
    let mut settings =
        resolve_task_approval_settings(ApprovalPrincipal::new("host", "ws").unwrap(), &source)
            .unwrap();
    settings.apply_conversation_modes(&json!({"permission_mode":"readonly"}));
    task.approval = Some(settings);
    runtime.store().unwrap().tasks.insert("task".into(), task);
    assert!(runtime.computer_schema("task").is_none());
    runtime.configure_desktop_browser(Some(bridge)).unwrap();
    assert!(runtime.computer_schema("unknown").is_none());
    let mut meta = Map::new();
    let initial = state::initial(
        &runtime,
        &runtime.store().unwrap(),
        "ws",
        conversation,
        &json!(0),
        &mut meta,
    );
    let schema = runtime.computer_schema("task");
    let request = json!({"action":"status", "arguments":{}});
    let response = timeout(
        Duration::from_secs(3),
        runtime.execute_computer("task", request.clone()),
    )
    .await
    .unwrap();
    if PLATFORM_SUPPORTED {
        assert!(initial.unwrap().contains("已关闭"));
        assert_eq!(meta["computer_use_notified"], false);
        assert_eq!(schema.unwrap()["function"]["name"], "computer_use");
        assert_eq!(response["success"], false);
        assert_eq!(response["code"], "computer_disabled");
        let (probe, identity) = received.try_recv().unwrap();
        assert_eq!(probe, "probe");
        assert_eq!(identity["conversation"], conversation);
        let (call, envelope) = received.try_recv().unwrap();
        assert_eq!(call, "call");
        assert_eq!(envelope["request"], request);
        assert_eq!(envelope["readonly"], true);
        assert_eq!(envelope["workspace"], "ws");
        assert_eq!(envelope["conversation"], conversation);
    } else {
        assert!(initial.is_none() && schema.is_none());
        assert_eq!(response["code"], "computer_use_unavailable");
    }
    runtime
        .store()
        .unwrap()
        .tasks
        .get_mut("task")
        .unwrap()
        .approval = None;
    assert!(runtime.computer_schema("task").is_none());
    runtime.store().unwrap().tasks.remove("task");
    runtime
        .store()
        .unwrap()
        .delete_conversation("ws", conversation)
        .unwrap();
    if PLATFORM_SUPPORTED {
        let (op, identity) = timeout(Duration::from_secs(3), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(op, "release");
        assert_eq!(
            identity,
            json!({"workspace":"ws", "conversation":conversation})
        );
    }
    assert!(received.try_recv().is_err());
    server.abort();
    drop(runtime);
    fs::remove_dir_all(root).unwrap();
}
