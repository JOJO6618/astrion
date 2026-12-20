use super::*;
use crate::approval::ExecutionMode;

#[tokio::test]
async fn data_protection_tests_block_native_and_attachment_paths_without_removing_memory() {
    let mut f = Fixture::new();
    let deploy = f.root.join("deploy");
    f.file = deploy.join("example.txt");
    fs::write(&f.file, "private").unwrap();
    fs::write(
        deploy.join("host_sandbox_policy.json"),
        json!({
            "macos_writable_paths": [f.root, deploy],
            "workspaces": {(f.workspace.path.to_string_lossy()): {"writable": [deploy]}}
        })
        .to_string(),
    )
    .unwrap();
    let (task, conversation, _) = f.admit(f.attach());
    f.assert_cannot_read(&task, &f.file).await;
    assert_eq!(
        f.write(&task, "write_file", json!({"content":"changed"}))
            .await["success"],
        false
    );
    assert_eq!(fs::read_to_string(&f.file).unwrap(), "private");
    assert!(
        for_process(&f.runtime.store().unwrap(), "ws", &conversation)
            .unwrap()
            .is_empty()
    );
    assert!(
        f.runtime
            .check_host_data_path(ExecutionMode::Direct, &f.file)
            .is_ok()
    );
    let namespace = crate::knowledge::workspace_namespace(&f.workspace.path).unwrap();
    let memory = f.root.join("data/memory").join(namespace);
    fs::create_dir_all(&memory).unwrap();
    let file = memory.join("MEMORY.md");
    fs::write(&file, "note").unwrap();
    assert_eq!(f.read(&task, &file).await.unwrap()["success"], true);
    let child = |path: &Path| {
        f.runtime
            .read_child_project_memory("ws", &f.workspace.path, &json!({"path":path,"type":"read"}))
            .unwrap()
    };
    assert_eq!(child(&file)["success"], true);
    assert_eq!(
        child(&f.root.join("data/memory/other/MEMORY.md"))["success"],
        false
    );
    assert!(
        f.runtime
            .check_host_data_path(ExecutionMode::Sandbox, &file)
            .is_err()
    );
    assert!(
        f.runtime
            .check_host_data_path(
                ExecutionMode::Sandbox,
                &f.workspace.path.join(".astrion/worktrees/new")
            )
            .is_ok()
    );
}
