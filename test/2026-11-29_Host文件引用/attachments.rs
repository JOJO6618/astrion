use super::*;
use axum::{body::Body, http::Request};
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

use crate::{
    approval::ApprovalPrincipal,
    catalog::CatalogSource,
    runtime::{
        ModelConfig, TaskAdmission, approval::workspace_write_request, guidance,
        resolve_task_approval_settings,
    },
    tools::ToolSet,
};

#[path = "../2026-12-18_沙箱数据保护/files.rs"]
mod data_protection_tests;

struct Fixture {
    root: PathBuf,
    runtime: Runtime,
    workspace: RegisteredWorkspace,
    file: PathBuf,
    sibling: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::current_dir()
            .unwrap()
            .join(format!(".attachment-test-{}", Uuid::new_v4().simple()));
        let workspace = root.join("workspace");
        let originals = root.join("originals");
        fs::create_dir_all(&workspace).unwrap();
        fs::create_dir(&originals).unwrap();
        let workspace = workspace.canonicalize().unwrap();
        let file = originals.join("data.without-approved-extension");
        let sibling = originals.join("other.txt");
        fs::write(&file, "line one\nline two\nline three\n").unwrap();
        fs::write(&sibling, "other").unwrap();
        let data = root.join("data");
        let runtime = Runtime::open(&data).unwrap();
        runtime
            .configure_host_processes(&root.join("deploy"))
            .unwrap();
        fs::write(
            data.join("personalization.json"),
            br#"{"default_permission_mode":"unrestricted","default_work_mode":"execute"}"#,
        )
        .unwrap();
        runtime
            .bind_workspace_with_tools(
                "ws",
                &workspace,
                ToolSet::for_workspace(&workspace, &data).unwrap(),
            )
            .unwrap();
        Self {
            root,
            runtime,
            workspace: RegisteredWorkspace {
                id: "ws".into(),
                label: "Fixture".into(),
                path: workspace,
            },
            file,
            sibling,
        }
    }

    fn attach(&self) -> Value {
        json!({"message":"Use the attachment","files":[self.file],"host_files":[self.file]})
    }

    fn admit(&self, payload: Value) -> (String, String, Vec<Value>) {
        let data = self.root.join("data");
        let source = CatalogSource::with_paths(&self.root, &self.root.join("deploy"), &data);
        let approval =
            resolve_task_approval_settings(ApprovalPrincipal::new("host", "ws").unwrap(), &source)
                .unwrap();
        let mut store = self.runtime.store().unwrap();
        let tools = store.workspace_tools["ws"].clone();
        let model = ModelConfig::fixed(
            "http://127.0.0.1:9/v1/chat/completions".into(),
            None,
            "fixture".into(),
        );
        let admission = self
            .runtime
            .admit_task(
                &mut store,
                "ws",
                &payload,
                &model,
                TaskAdmission {
                    first_submission: None,
                    exclusive_workspace: false,
                    title: None,
                    metadata: None,
                    new_conversation_id: None,
                    user_message_metadata: None,
                    tools: Arc::new(tools),
                },
                Some(approval),
            )
            .unwrap();
        (
            admission.task_id,
            admission.conversation_id,
            admission.messages,
        )
    }

    async fn read(&self, task: &str, path: &Path) -> Option<Value> {
        self.runtime
            .read_authorized_host_path(task, &json!({"path":path, "type":"read"}))
            .await
            .unwrap()
    }

    async fn assert_cannot_read(&self, task: &str, path: &Path) {
        let result = self.read(task, path).await;
        assert_eq!(
            result.as_ref().map(|value| &value["success"]),
            Some(&Value::Bool(false)),
            "{result:?}"
        );
    }

    async fn write(&self, task: &str, tool: &str, mut arguments: Value) -> Value {
        arguments["file_path"] = json!(self.file);
        let request = workspace_write_request("write-attachment", tool, arguments).unwrap();
        let writer = self.runtime.store().unwrap().workspace_tools["ws"]
            .writer()
            .unwrap();
        self.runtime
            .execute_workspace_write(writer, task, request, &[], &[])
            .await
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.runtime.shutdown_process_resources();
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn host_file_grant_is_committed_with_message_and_survives_atomic_edits() {
    let fixture = Fixture::new();
    let (task, conversation, model) = fixture.admit(fixture.attach());
    let (other_task, other_conversation, _) =
        fixture.admit(json!({"message":"Separate conversation"}));
    assert!(model.iter().any(|message| {
        message["content"]
            .as_str()
            .is_some_and(|text| text.contains(fixture.file.to_str().unwrap()))
    }));
    assert!(
        fixture
            .runtime
            .session_history("ws", &conversation)
            .unwrap()["conversation"]["messages"].as_array().unwrap().iter()
            .any(|row| row["metadata"]["files"].is_array())
    );
    assert!(!fixture.workspace.path.join(".astrion/user_upload").exists());
    fixture.assert_cannot_read(&task, &fixture.sibling).await;
    fixture.assert_cannot_read(&other_task, &fixture.file).await;
    let read = fixture.read(&task, &fixture.file).await.unwrap();
    assert_eq!(read["success"], true, "{read}");
    assert_eq!(read["path"], json!(fixture.file));
    let written = fixture
        .write(
            &task,
            "write_file",
            json!({"content":"first\nsecond\nthird\n"}),
        )
        .await;
    assert_eq!(written["success"], true, "{written}");
    let edited = fixture.write(&task, "edit_file", json!({"replacements":[{"old_string":"first\nsecond\nthird", "new_string":"first\nedited\nthird"}]})).await;
    assert_eq!(edited["success"], true, "{edited}");
    assert_eq!(
        fs::read_to_string(&fixture.file).unwrap().lines().nth(1),
        Some("edited")
    );
    {
        let store = fixture.runtime.store().unwrap();
        let (header, _) = store.header("ws", &conversation).unwrap();
        let grants = header["metadata"][GRANTS].clone();
        store
            .update_agent_metadata("ws", &other_conversation, |meta| meta[GRANTS] = grants)
            .unwrap();
    }
    fixture.assert_cannot_read(&other_task, &fixture.file).await;
    fs::rename(&fixture.file, fixture.file.with_extension("moved")).unwrap();
    fs::write(&fixture.file, "replacement").unwrap();
    let stale = fixture.read(&task, &fixture.file).await.unwrap();
    assert_eq!(stale["success"], false, "{stale}");
}

#[tokio::test]
async fn host_file_grant_is_activated_only_when_guidance_is_consumed() {
    let fixture = Fixture::new();
    let (task, conversation, _) = fixture.admit(json!({"message":"Start"}));
    fs::OpenOptions::new()
        .write(true)
        .open(&fixture.file)
        .unwrap()
        .set_len(51 * 1024 * 1024)
        .unwrap();
    let router = guidance::router(fixture.runtime.clone())
        .layer(Extension(fixture.workspace.clone()))
        .layer(Extension(ApprovalPrincipal::new("host", "ws").unwrap()));
    let response = router
        .oneshot(
            Request::post(format!("/api/tasks/{task}/runtime_guidance"))
                .header("content-type", "application/json")
                .body(Body::from(fixture.attach().to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    fs::OpenOptions::new()
        .write(true)
        .open(&fixture.file)
        .unwrap()
        .set_len(16)
        .unwrap();
    fixture.assert_cannot_read(&task, &fixture.file).await;
    {
        let store = fixture.runtime.store().unwrap();
        let consumed =
            guidance::consume(&store, &store.tasks[&task], &[], super::super::now(), false).unwrap();
        drop(consumed);
    }
    assert_eq!(
        fixture.read(&task, &fixture.file).await.unwrap()["success"],
        true
    );
    assert_eq!(
        fixture
            .runtime
            .store()
            .unwrap()
            .header("ws", &conversation)
            .unwrap()
            .0["metadata"]["runtime_message_queue"]["guidance"],
        json!([])
    );
}

#[tokio::test]
async fn host_file_grant_picker_lists_entries_without_modifying_authority() {
    let fixture = Fixture::new();
    let (task, _, _) = fixture.admit(json!({"message": "Start"}));
    let router =
        browser_router(fixture.runtime.clone()).layer(Extension(fixture.workspace.clone()));
    let response = router
        .clone()
        .oneshot(
            Request::get("/api/host/file-attachments")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let result: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(result["directory"], json!(fixture.workspace.path));
    let parent = result["parent"].as_str().unwrap();
    let encoded = percent_encoding::utf8_percent_encode(parent, percent_encoding::NON_ALPHANUMERIC);
    let url = format!("/api/host/file-attachments?directory={encoded}");
    let response = router
        .oneshot(Request::get(url).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let result: Value = serde_json::from_slice(&body).unwrap();
    let entries = result["entries"].as_array().unwrap();
    assert!(
        entries
            .iter()
            .any(|item| item["name"] == "originals" && item["directory"] == true)
    );
    assert!(!entries.iter().any(|item| item["name"] == "data"));
    fixture.assert_cannot_read(&task, &fixture.file).await;
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn host_file_grant_sets_exact_macos_command_access() {
    use crate::{
        approval::ExecutionMode,
        process_runtime::{Invocation, Network, Owner, SandboxAccess, Scope},
    };
    use std::time::Duration;

    let fixture = Fixture::new();
    let (_, conversation, _) = fixture.admit(fixture.attach());
    let run = async |write: bool, script: &str| {
        let operation = {
            let mut store = fixture.runtime.store().unwrap();
            let files = for_process(&store, "ws", &conversation).unwrap();
            assert_eq!(files.len(), 1);
            let owner = Owner {
                user: "host".into(),
                workspace_id: "ws".into(),
                workspace: fixture.workspace.path.clone(),
                conversation: conversation.clone(),
                actor: None,
            };
            let scope = Scope {
                owner,
                mode: ExecutionMode::Sandbox,
                execution_root: fixture.workspace.path.clone(),
                access: SandboxAccess {
                    write,
                    network: Network::None,
                },
                approval_required: false,
            };
            store.process_resources.start_with_attachments(
                scope,
                Invocation::Command {
                    command: script.into(),
                    timeout: Duration::from_secs(5),
                    background: false,
                    full_access: false,
                    modified_files: Vec::new(),
                },
                &files,
                None,
            )
        };
        operation
            .expect("start attachment sandbox")
            .finish()
            .await
            .0
    };
    let quoted = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', "'\\''"));
    let file = quoted(&fixture.file);
    let sibling = quoted(&fixture.sibling);
    let new_file = quoted(&fixture.sibling.with_extension("new"));
    let read_only = run(
        false,
        &format!("cat {file} >/dev/null && ! cat {sibling} && ! (printf blocked > {file})"),
    )
    .await;
    assert_eq!(read_only["success"], true, "{read_only}");
    let writable = run(true, &format!("printf changed > {file} && ! (printf blocked > {sibling}) && ! (printf blocked > {new_file})")).await;
    assert_eq!(writable["success"], true, "{writable}");
    assert_eq!(fs::read_to_string(&fixture.file).unwrap(), "changed");
    assert_eq!(fs::read_to_string(&fixture.sibling).unwrap(), "other");
}
