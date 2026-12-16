use super::*;
use crate::runtime::Runtime;
use crate::runtime::asta::{state, tests::Fixture};
use axum::{Router, routing::post};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};
use tokio::sync::{Semaphore, mpsc};

async fn fixture() -> (
    Fixture,
    Asta,
    Arc<Semaphore>,
    mpsc::UnboundedReceiver<Value>,
    tokio::task::JoinHandle<()>,
) {
    let fixture = Fixture::new();
    let permits = Arc::new(Semaphore::new(0));
    let (send, receive) = mpsc::unbounded_channel();
    let app = Router::new().route("/chat/completions", post({
        let permits = permits.clone();
        move |axum::Json(body): axum::Json<Value>| {
            let permits = permits.clone(); let send = send.clone();
            async move {
                send.send(body).unwrap();
                permits.acquire().await.unwrap().forget();
                ([("content-type","text/event-stream")], "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"delegated final\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    state::save(&fixture.root.join("config/custom_models.json"), &json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"}]})).unwrap();
    state::save(&fixture.data.join("personalization.json"), &json!({"default_model":"fixture","default_work_mode":"execute","default_permission_mode":"readonly","default_execution_mode":"sandbox","default_network_permission":"restricted","git_worktree_enabled":false,"browser_tools_default":false})).unwrap();
    let personal = crate::web_assets::personalization::Personalization::new(
        fixture.catalog(),
        fixture.root.join("global-skills"),
        fixture.root.join("private-skills"),
    );
    let runtime = Runtime::open(&fixture.data)
        .unwrap()
        .with_personalization(personal);
    let service = fixture.service(runtime);
    service
        .configure(&json!({"enabled":true,"model":"fixture"}))
        .unwrap();
    {
        let mut saved = service.state().unwrap();
        saved.welcomed = true;
        service.persist(&saved).unwrap();
    }
    (fixture, service, permits, receive, server)
}
fn receipt(service: &Asta, call: &str) -> (PathBuf, Value) {
    let key = crate::conversation_transfer::sha256(format!("source/{call}").as_bytes());
    let path = service.0.root.join("dispatch").join(format!("{key}.json"));
    let value = state::load(&path).unwrap();
    (path, value)
}
async fn received(requests: &mut mpsc::UnboundedReceiver<Value>) -> Value {
    tokio::time::timeout(std::time::Duration::from_secs(10), requests.recv())
        .await
        .unwrap()
        .unwrap()
}
async fn finished(service: &Asta, task: &str) {
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while service.0.runtime.store().unwrap().tasks[task].status == Status::Running {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_dispatch_copies_materials_into_target_and_reports_once_after_disable() {
    let (fixture, service, permits, mut requests, server) = fixture().await;
    let source = fixture.data.join("asta/archives/note.md");
    std::fs::write(&source, b"private material selected for this task").unwrap();
    let image = fixture.project.join("photo.png");
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(1, 1)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&image, bytes.get_ref()).unwrap();
    let args = json!({"workspace_id":"default","message":"Use selected attachments","attachments":[{"type":"file","path":source},{"type":"image","path":image}]});
    service
        .dispatch_conversation("source", "new", true, &args)
        .unwrap();
    let (_, saved) = receipt(&service, "new");
    let task = saved["task_id"].as_str().unwrap();
    let destination = saved["payload"]["files"][0].as_str().unwrap();
    assert!(destination.starts_with(".astrion/user_upload/"));
    assert_eq!(
        std::fs::read(fixture.project.join(destination)).unwrap(),
        std::fs::read(source).unwrap()
    );
    assert_eq!(
        std::fs::read(
            fixture
                .project
                .join(saved["payload"]["images"][0]["path"].as_str().unwrap())
        )
        .unwrap(),
        *bytes.get_ref()
    );
    let request = received(&mut requests).await;
    assert!(request.to_string().contains("Use selected attachments"));
    assert_eq!(
        service
            .dispatch_conversation("source", "new", true, &args)
            .unwrap()["duplicate"],
        true
    );
    assert_eq!(
        std::fs::read_dir(fixture.project.join(".astrion/user_upload"))
            .unwrap()
            .count(),
        2
    );
    assert!(
        crate::tools::read_file::ReadFile::open(&fixture.data.join("asta/archives"), &fixture.data)
            .is_err()
    );
    service.configure(&json!({"enabled":false})).unwrap();
    assert!(!service.0.runtime.store().unwrap().tasks[task].cancel_requested);
    permits.add_permits(1);
    finished(&service, task).await;
    service.poll_delegated().unwrap();
    service.poll_delegated().unwrap();
    let (_, saved) = receipt(&service, "new");
    assert_eq!(saved["report"]["status"], "succeeded");
    assert_eq!(saved["report"]["final_text"], "delegated final");
    assert_eq!(saved["status"], "reported");
    let results = std::fs::read_dir(service.0.root.join("inbox"))
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("dispatch-result-")
        })
        .count();
    assert_eq!(results, 1);
    assert!(requests.try_recv().is_err());
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_dispatch_busy_guidance_recovers_missing_link_and_keeps_actual_report() {
    let (_fixture, service, permits, mut requests, server) = fixture().await;
    service
        .dispatch_conversation(
            "source",
            "first",
            true,
            &json!({"workspace_id":"default","message":"first instruction"}),
        )
        .unwrap();
    received(&mut requests).await;
    let (_, first) = receipt(&service, "first");
    let task = first["task_id"].as_str().unwrap();
    service.dispatch_conversation("source", "guidance", false, &json!({"workspace_id":"default","conversation_id":first["conversation_id"],"message":"second instruction"})).unwrap();
    // Reproduce process loss between guidance enqueue and receipt linkage.
    let (path, mut saved) = receipt(&service, "guidance");
    saved.as_object_mut().unwrap().remove("task_id");
    saved["status"] = json!("preparing");
    state::save(&path, &saved).unwrap();
    permits.add_permits(1);
    let next = received(&mut requests).await;
    assert!(next.to_string().contains("second instruction"));
    permits.add_permits(1);
    finished(&service, task).await;
    let saved: Value = state::load(&path).unwrap();
    assert_eq!(saved["task_id"], task);
    assert_eq!(saved["report"]["instruction_consumed"], true);
    service.poll_delegated().unwrap();
    let saved: Value = state::load(&path).unwrap();
    assert_eq!(saved["report"]["final_text"], "delegated final");
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asta_dispatch_restart_without_terminal_receipt_reports_interrupted() {
    let (fixture, service, permits, mut requests, server) = fixture().await;
    service
        .dispatch_conversation(
            "source",
            "restart",
            true,
            &json!({"workspace_id":"default","message":"admitted but not terminal"}),
        )
        .unwrap();
    received(&mut requests).await;
    let (path, mut saved) = receipt(&service, "restart");
    let task = saved["task_id"].as_str().unwrap().to_owned();
    service.0.runtime.cancel_task("default", &task).unwrap();
    finished(&service, &task).await;
    // Preserve the admitted user row, but remove all in-memory and durable terminal evidence.
    saved.as_object_mut().unwrap().remove("task_id");
    saved.as_object_mut().unwrap().remove("report");
    saved["status"] = json!("preparing");
    state::save(&path, &saved).unwrap();
    drop(service);
    let reopened = fixture.service(Runtime::open(&fixture.data).unwrap());
    reopened.poll_delegated().unwrap();
    let saved: Value = state::load(&path).unwrap();
    assert_eq!(saved["report"]["status"], "interrupted");
    assert_eq!(saved["report"]["final_text"], "");
    assert_eq!(saved["report"]["instruction_consumed"], true);
    permits.add_permits(1);
    server.abort();
}

include!("../2026-12-16_Asta输入栏/dispatch.rs");
