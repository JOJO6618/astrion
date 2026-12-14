use super::*;
use crate::{
    catalog::CatalogSource,
    legacy::LegacyDocument,
    runtime::{Runtime, store::TaskStart, thinking::ThinkingStream},
    web_status::{self, WebStatusConfig},
    worktree::Target,
};
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use std::{fs, process::Command};
use tower::ServiceExt;

#[tokio::test]
async fn file_origin_survives_reload_and_serves_original_bytes() {
    let dir = std::env::temp_dir().join(format!("origin-http-{}", uuid::Uuid::new_v4()));
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).unwrap();
    let repo = crate::project_git::canonicalize(&repo).unwrap();
    let data = dir.join("data");
    let git = |args: &[&str]| {
        let result = Command::new("git")
            .current_dir(&repo)
            .env(
                "GIT_CONFIG_GLOBAL",
                crate::project_git::command::NULL_DEVICE,
            )
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@local.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    git(&["init", "-b", "main"]);
    fs::write(repo.join("same.md"), "main").unwrap();
    git(&["add", "same.md"]);
    git(&["commit", "-m", "fixture"]);
    let runtime = Runtime::open(&data).unwrap();
    let id = "conv_origin_test";
    runtime.bind_workspace("ws", &repo).unwrap();
    runtime
        .store()
        .unwrap()
        .persist(
            "ws",
            LegacyDocument::from_value(json!({"id":id,"title":"fixture",
        "metadata":{"project_path":repo,"git_worktree_enabled":true,"work_mode":"execute","permission_mode":"approval"},
        "messages":[{"role":"user","content":"fixture","message_id":"anchor"}]}))
            .unwrap(),
            true,
        )
        .unwrap();
    let create = |name: &str| {
        let state = runtime
            .change_worktree(
                "ws",
                id,
                Some(Target::Create {
                    branch_name: name.into(),
                    start_ref: "HEAD".into(),
                    include_uncommitted: false,
                }),
            )
            .unwrap();
        let tree = PathBuf::from(state["state"]["directory"].as_str().unwrap());
        fs::write(tree.join("same.md"), name).unwrap();
        tree
    };
    let a = create("branch-a");
    let (cancel, _receiver) = tokio::sync::oneshot::channel();
    let mut task = Task::new(
        TaskStart {
            id: "fixture".into(),
            created_at: super::super::now(),
            message: "fixture".into(),
            model_key: None,
            message_source: None,
        },
        "ws",
        id.into(),
        cancel,
    );
    task.version_message_id = Some("anchor".into());
    task.execution_root = Some(a.clone());
    runtime.store().unwrap().register_task(task);
    record(
        &mut runtime.store().unwrap(),
        "fixture",
        &a,
        RecordedWrite {
            path: "same.md".into(),
            before: FileText::Missing,
            after: FileText::Text("branch-a".into()),
        },
        "write",
    )
    .unwrap();
    let mut stream = ThinkingStream::new(&runtime, "fixture", "response", None);
    stream.push_text("【file:same.md#L1】").unwrap();
    stream.end().unwrap();
    let origin = stream.display_blocks()[0]["file_origin"]
        .as_str()
        .unwrap()
        .to_owned();
    drop(stream);
    runtime
        .record_preview_file("fixture", "index.html")
        .unwrap();
    runtime.store().unwrap().tasks.remove("fixture");
    let b = create("branch-b");
    runtime
        .record_child_file("ws", id, &b, "same.md", "edit")
        .unwrap();
    let app = web_status::router(WebStatusConfig {
        runtime: runtime.clone(),
        catalog: CatalogSource::with_paths(&dir, &dir.join("config"), &data),
        data_dir: data.clone(),
        workspace_id: "ws".into(),
        project_path: repo.clone(),
        version: "test".into(),
    });
    let get = |uri: String| {
        let app = app.clone();
        async move {
            let response = app
                .oneshot(Request::get(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 1_000_000).await.unwrap();
            assert!(status.is_success(), "{status}: {bytes:?}");
            bytes
        }
    };
    for exit in [false, true] {
        if exit {
            runtime.change_worktree("ws", id, None).unwrap();
        }
        let snapshot: Value =
            serde_json::from_slice(&get(format!("/api/conversations/{id}/bootstrap")).await)
                .unwrap();
        let files = snapshot["data"]["edited_files"].as_array().unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0]["path"], format!("{origin}/same.md"));
        assert_eq!(
            snapshot["data"]["preview_targets"][0]["path"],
            format!("{origin}/index.html")
        );
        for endpoint in ["file/content", "download/file"] {
            for (entry, expected) in files.iter().zip(["branch-a", "branch-b"]) {
                assert_eq!(
                    get(format!(
                        "/api/{endpoint}?path={}",
                        entry["path"].as_str().unwrap()
                    ))
                    .await,
                    expected
                );
            }
        }
    }
    fs::remove_dir_all(dir).unwrap();
}
