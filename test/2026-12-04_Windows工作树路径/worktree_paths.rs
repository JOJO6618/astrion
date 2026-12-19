use super::*;
use crate::project_git::path_for_git;

#[tokio::test]
async fn worktree_tools_create_enter_and_exit_with_native_workspace_root() {
    let fixture = Fixture::new();
    let runtime = &fixture.runtime;
    let workspace = &fixture.workspace;
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(path_for_git(workspace).as_os_str())
            .args(args)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", crate::project_git::runner::NULL_DEVICE)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    };
    git(&["init", "-b", "main"]);
    git(&["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
          "commit", "--allow-empty", "-m", "initial"]);
    let outside = fixture.root.join("workspace-other");
    git(&["worktree", "add", "-b", "external", outside.to_str().unwrap()]);
    // A production checkout is a sibling of the protected deployment directory.
    runtime.configure_host_processes(&fixture.root.join("deploy")).unwrap();
    let conversation = fixture.admit("switch", HOST,
        json!({"default_work_mode":"execute","default_permission_mode":"unrestricted"}), json!({}));
    {
        let mut store = runtime.store().unwrap();
        let mut raw = store.read("workspace", &conversation).unwrap().into_raw();
        raw["metadata"]["git_worktree_enabled"] = json!(true);
        store.persist("workspace", crate::runtime::LegacyDocument::from_value(raw).unwrap(), false).unwrap();
    }

    let run = |name: &'static str, args: Value| async move {
        runtime.execute_worktree_tool("switch", name, &args).await.unwrap().0
    };
    let external = run("enter_worktree", json!({"target":{"action":"enter","branch_name":"external"}})).await;
    assert_eq!(external["success"], false, "{external}");
    assert!(external["error"].as_str().unwrap().contains("路径授权"), "{external}");
    let (created, tools) = runtime.execute_worktree_tool("switch", "enter_worktree", &json!({
        "target":{"action":"create","branch_name":"managed","start_ref":"HEAD","include_uncommitted":false}
    })).await.unwrap();
    assert_eq!(created["success"], true, "{created}");
    let tools = tools.expect("worktree-bound file tools");
    let saved = Path::new(created["state"]["directory"].as_str().unwrap());
    let native = saved.canonicalize().unwrap();
    assert!(native.starts_with(workspace));
    #[cfg(windows)]
    {
        assert_ne!(saved, native.as_path());
        let blocked = native.join("private");
        let policy = json!({"windows_deny_read_paths":[blocked]});
        assert!(crate::runtime::host_policy::forbidden_path(&saved.join("private"), &policy).unwrap());
    }
    assert_eq!(runtime.inspect_worktree("workspace", &native).unwrap()["inside_workspace"], true);
    let native_file = native.join("note.txt");
    fs::write(&native_file, "worktree file").unwrap();
    assert_eq!(live_scope(&runtime.store().unwrap(), "switch").unwrap().0.execution_root, native);
    for file in [saved.join("note.txt"), native_file] {
        let args = json!({"path":file});
        assert!(runtime.read_authorized_host_path("switch", &args).await.unwrap().is_none());
        let result = tools.execute("read_file", args).await.unwrap();
        assert_eq!(result["success"], true, "{result}");
    }
    let traversal = runtime.read_authorized_host_path("switch", &json!({"path":"../note.txt"})).await.unwrap().unwrap();
    assert_eq!(traversal["success"], false, "{traversal}");

    let exited = run("exit_worktree", json!({})).await;
    assert_eq!(exited["success"], true, "{exited}");
    {
        let store = runtime.store().unwrap();
        assert_eq!(live_scope(&store, "switch").unwrap().0.execution_root, *workspace);
        let (header, _) = store.header("workspace", &conversation).unwrap();
        assert!(Runtime::worktree_execution_root(&store, "workspace", &header["metadata"]).unwrap().is_none());
    }
    let entered = run("enter_worktree", json!({"target":{"action":"enter","branch_name":"managed"}})).await;
    assert_eq!(entered["success"], true, "{entered}");
    assert_eq!(entered["state"]["directory"], created["state"]["directory"]);
}
