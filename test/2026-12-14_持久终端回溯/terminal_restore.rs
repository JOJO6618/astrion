use super::{Fixture, ID, StatusCode, Value, WORKSPACE, fs, json, message, request};
use crate::process_runtime::{ExecutionMode, Invocation, Network, Owner, SandboxAccess, Scope};
use std::time::Duration;

#[tokio::test]
async fn live_terminal_survives_both_restore_scopes_while_commands_still_block() {
    let f = Fixture::new();
    f.runtime
        .configure_host_processes(&f.root.join("deploy"))
        .unwrap();
    let store = f.runtime.store().unwrap();
    if !store
        .process_resources
        .available_mode(ExecutionMode::Direct)
    {
        return; // Linux root and hosts without a native shell cannot run this fixture.
    }
    drop(store);
    let owner = Owner {
        user: "fixture".into(),
        workspace_id: WORKSPACE.into(),
        workspace: f.work.clone(),
        conversation: ID.into(),
        actor: None,
    };
    let start = |invocation| {
        let scope = Scope {
            owner: owner.clone(),
            execution_root: f.work.clone(),
            access: SandboxAccess {
                write: true,
                network: Network::None,
            },
            mode: ExecutionMode::Direct,
            approval_required: false,
        };
        f.runtime
            .store()
            .unwrap()
            .process_resources
            .start(scope, invocation)
            .unwrap()
    };
    let terminal = || {
        let store = f.runtime.store().unwrap();
        let list = store.process_resources.terminal_list(Some(&owner));
        let session = &list["sessions"][0];
        assert_eq!(session["session_name"], "preview");
        assert_eq!(session["is_running"], true);
        session["start_time"].clone()
    };
    let prefix = message("before");
    f.insert(ID, Value::Null, vec![prefix.clone()]);
    request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
    start(Invocation::Open {
        name: "preview".into(),
        cwd: ".".into(),
    });
    let started = terminal();
    let file = f.work.join("notes.txt");
    for (scope, expected) in [
        ("conversation_only", "new"),
        ("workspace_and_conversation", "old"),
    ] {
        fs::write(&file, "old").unwrap();
        let task = f.admit(ID, "edit notes");
        f.write_as_main(&task, &f.work, "notes.txt", b"new");
        f.finish_main(&task);
        let body = json!({"actor_id":"main", "seq":1, "mode":"overwrite", "tracking_mode":scope});
        let status = || request(&f, "GET", ID, "", Value::Null, StatusCode::OK);
        let command = start(Invocation::Command {
            command: "sleep 30".into(),
            timeout: Duration::from_secs(35),
            background: false,
            full_access: false,
            modified_files: vec![],
        });
        assert_eq!(status().await["data"]["restore_available"], false);
        request(
            &f,
            "POST",
            ID,
            "/restore",
            body.clone(),
            StatusCode::CONFLICT,
        )
        .await;
        drop(command);
        assert_eq!(status().await["data"]["restore_available"], true);
        request(&f, "POST", ID, "/restore", body, StatusCode::OK).await;
        assert_eq!(f.document(ID)["messages"], json!([prefix]));
        assert_eq!(fs::read_to_string(&file).unwrap(), expected);
        assert_eq!(terminal(), started);
    }
    f.runtime.shutdown_process_resources().unwrap();
}
