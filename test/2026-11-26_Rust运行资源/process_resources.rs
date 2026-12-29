use super::*;
use crate::{
    approval::ApprovalPrincipal,
    catalog::CatalogSource,
    runtime::{approval::resolve_task_approval_settings, store::{Task, TaskStart}},
};

struct Fixture {
    root: std::path::PathBuf,
    workspace: std::path::PathBuf,
    runtime: Runtime,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("astrion-process-test-{}", Uuid::new_v4()));
        let workspace = root.join("workspace");
        fs::create_dir_all(&workspace).unwrap();
        let data = root.join("data");
        let runtime = Runtime::open(&data).unwrap();
        runtime.bind_workspace("workspace", &workspace).unwrap();
        Self { root, workspace: workspace.canonicalize().unwrap(), runtime }
    }

    fn admit(&self, task_id: &str, user: &str, defaults: Value, modes: Value) -> String {
        let session = self.runtime.create_session("workspace", &json!({})).unwrap();
        let id = session["conversation_id"].as_str().unwrap().to_owned();
        let principal = ApprovalPrincipal::new(user, "workspace").unwrap();
        let data = self.root.join("data");
        fs::write(data.join("personalization.json"), defaults.to_string()).unwrap();
        let source = CatalogSource::with_paths(&self.root, &self.root, &data);
        let mut approval = resolve_task_approval_settings(principal, &source).unwrap();
        approval.apply_conversation_modes(&modes);
        let (cancel, _) = tokio::sync::oneshot::channel();
        let start = TaskStart {
            id: task_id.into(),
            message: "Process resource fixture".into(),
            created_at: crate::runtime::now(),
            model_key: None,
            message_source: None,
        };
        let mut task = Task::new(start, "workspace", id.clone(), cancel);
        task.approval = Some(approval);
        self.runtime.store().unwrap().tasks.insert(task_id.into(), task);
        id
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[tokio::test]
async fn idle_background_batch_enters_history_and_model_input_in_one_task() {
    let fixture = Fixture::new();
    let runtime = &fixture.runtime;
    let workspace = "workspace";
    let session = runtime.create_session(workspace, &json!({})).unwrap();
    let id = session["conversation_id"].as_str().unwrap();
    let first = notice_message(&json!({"command_id":"first","command":"pwd","return_code":0}), 1.0, false);
    let last = notice_message(&json!({"command_id":"last","command":"ls","return_code":0}), 2.0, false);
    let payload = json!({"conversation_id":id,"message":last["content"],"message_source":"background_command"});
    let model = ModelConfig::fixed("http://127.0.0.1:9/v1/chat/completions".into(), None, "fixture".into());
    let admission = TaskAdmission {
        first_submission: None,
        exclusive_workspace: false,
        title: None,
        metadata: None,
        new_conversation_id: None,
        user_message_metadata: Some(last["metadata"].clone()),
        tools: std::sync::Arc::new(runtime.tools.clone()),
    };
    let mut store = runtime.store().unwrap();
    let task = runtime.admit_goal_task_with_notice(&mut store, workspace, &payload, &model,
        admission, None, Origin::Automatic, super::super::AdmissionNotices {
            preceding: std::slice::from_ref(&first), ..Default::default()
        }).unwrap();
    let wire = task.messages.iter().filter(|row| row["role"] == "user").map(|row| &row["content"])
        .collect::<Vec<_>>();
    assert_eq!(wire.len(), 3);
    assert!(wire[0].as_str().unwrap().starts_with("<astrion_context>\n"));
    for (actual, notice) in wire[1..].iter().zip([&first, &last]) {
        assert_eq!(**actual, format!("<background_command source=\"background_command\">\n{}\n</background_command>", notice["content"].as_str().unwrap()));
    }
    let document = store.read(workspace, id).unwrap();
    let history = document.raw()["messages"].as_array().unwrap();
    assert_eq!(history.len(), 3);
    assert_eq!(history[0]["metadata"]["message_source"], "initial_context");
    assert_eq!(history[1]["metadata"]["starts_work"], false);
    assert_eq!(history[2]["metadata"]["starts_work"], true);
    assert_eq!(store.tasks[&task.task_id].work_speed_message_id.as_deref(), last["message_id"].as_str());
    for (stored, notice) in history[1..].iter().zip([first, last]) {
        assert_eq!(stored["message_id"], notice["message_id"]);
        assert_eq!(stored["content"], notice["content"]);
    }
    assert_eq!(store.tasks.len(), 1);
}

#[test]
fn command_scope_uses_workspace_and_effective_admission_modes() {
    let fixture = Fixture::new();
    let defaults = json!({"default_work_mode":"execute","default_permission_mode":"unrestricted"});
    let conversation = fixture.admit("write", HOST, defaults.clone(), json!({}));
    fixture.admit("readonly", HOST, defaults.clone(), json!({"permission_mode":"readonly","execution_mode":"direct"}));
    fixture.admit("approval", HOST, defaults.clone(), json!({"permission_mode":"approval"}));
    fixture.admit("plan", HOST, defaults.clone(), json!({"work_mode":"plan","execution_mode":"direct"}));
    fixture.admit("direct", HOST, defaults.clone(), json!({"execution_mode":"direct"}));
    fixture.admit("invalid", HOST, defaults.clone(), json!({"permission_mode":"unknown"}));
    fixture.admit("foreign", "other-user", defaults, json!({}));
    let mut store = fixture.runtime.store().unwrap();
    let (write, _) = live_scope(&store, "write").unwrap();
    assert_eq!(write.owner.conversation, conversation);
    assert_eq!(write.execution_root, fixture.workspace);
    assert_eq!(write.access, SandboxAccess { write: true, network: Network::Restricted });
    assert!(!write.approval_required);
    for id in ["readonly", "plan", "approval"] {
        let (scope, _) = live_scope(&store, id).unwrap();
        assert!(!scope.access.write);
        assert_eq!(scope.approval_required, id == "approval");
    }
    assert_eq!(live_scope(&store, "direct").unwrap().0.mode, ExecutionMode::Direct);
    for id in ["foreign", "invalid"] {
        assert!(live_scope(&store, id).is_err(), "{id}");
    }
    store.tasks.get_mut("write").unwrap().cancel_requested = true;
    assert!(live_scope(&store, "write").is_err());
}

#[test]
fn process_arguments_cannot_select_an_execution_root_or_escalate() {
    for forged in [
        json!({"command":"printf ok","timeout":1,"working_dir":"."}),
        json!({"command":"printf ok","timeout":1,"request_full_access":true}),
        json!({"command":"printf ok","timeout":1,"_execution_scope":"fixture"}),
    ] {
        assert!(Invocation::parse("run_command", &forged).is_err());
    }
    assert!(Invocation::parse("run_command", &json!({"command":"printf ok","timeout":1})).is_ok());
    assert!(readonly_command("pwd"));
    assert!(readonly_command("git status | head"));
    assert!(!readonly_command("printf fixture > file"));
    assert!(!readonly_command("ls\nmkdir unauthorized"));
}

#[tokio::test]
async fn monitor_snapshot_follows_task_identity_and_scope_removal() {
    let fixture = Fixture::new();
    let id = fixture.admit("task", HOST, json!({}), json!({}));
    fs::write(fixture.workspace.join("notes.txt"), "first line\nsecond line\n").unwrap();
    let display_id = Runtime::process_monitor_id();
    let snapshot = fixture.runtime.capture_process_monitor("task", &display_id, MonitorStage::Before,
        "read_file", &json!({"path":"notes.txt"})).await.unwrap();
    assert_eq!(snapshot["lines"], 2);
    let mut store = fixture.runtime.store().unwrap();
    assert!(store.process_resources.monitor("other-user", &display_id, MonitorStage::Before).is_none());
    let (owner, cached) = store.process_resources.monitor(HOST, &display_id, MonitorStage::Before).unwrap();
    assert_eq!(owner.conversation, id);
    assert_eq!(cached, snapshot);
    assert!(store.process_resources.monitor(HOST, &display_id, MonitorStage::After).is_none());
    Runtime::close_process_scope(&mut store, "other-workspace", Some(&id));
    assert!(store.process_resources.monitor(HOST, &display_id, MonitorStage::Before).is_some());
    Runtime::close_process_scope(&mut store, "workspace", Some(&id));
    assert!(store.process_resources.monitor(HOST, &display_id, MonitorStage::Before).is_none());
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires native Seatbelt without an enclosing sandbox"]
async fn native_seatbelt_runs_readonly_write_and_terminal_scopes() {
    let fixture = Fixture::new();
    fixture.runtime.configure_host_processes(&fixture.root.join("deploy")).unwrap();
    let defaults = json!({"default_work_mode":"execute","default_permission_mode":"unrestricted"});
    let readonly = fixture.admit("readonly", HOST, defaults.clone(), json!({"permission_mode":"readonly"}));
    let write = fixture.admit("write", HOST, defaults, json!({}));
    fs::write(fixture.workspace.join(".env"), "isolated private marker").unwrap();
    let command = |task, command: &str| {
        let args = json!({"command":command,"timeout":5});
        fixture.runtime.execute_process_tool(task, "command", "run_command", args, &[])
    };
    let shown = command("readonly", "printf readonly-ok").await.unwrap();
    assert_eq!(shown["output"], "readonly-ok", "{shown}");
    let denied = command("readonly", "printf denied > denied.txt").await.unwrap();
    assert_eq!(denied["success"], false, "{denied}");
    assert!(!fixture.workspace.join("denied.txt").exists());
    let secret = command("write", "cat .env").await.unwrap();
    assert_eq!(secret["success"], false, "{secret}");
    assert!(!secret["output"].as_str().unwrap_or("").contains("isolated private marker"));
    let created = command("write", "printf fixture > allowed.txt").await.unwrap();
    assert_eq!(created["success"], true, "{created}");
    assert_eq!(fs::read_to_string(fixture.workspace.join("allowed.txt")).unwrap(), "fixture");

    let open = fixture.runtime.execute_process_tool("write", "open", "terminal_session", json!({
        "action":"open","session_name":"fixture-terminal"
    }), &[]).await.unwrap();
    assert_eq!(open["success"], true, "{open}");
    let input = fixture.runtime.execute_process_tool("write", "input", "terminal_input", json!({
        "session_name":"fixture-terminal","command":"printf terminal-ok","output_wait":1
    }), &[]).await.unwrap();
    assert!(input["output"].as_str().unwrap_or("").contains("terminal-ok"), "{input}");
    let store = fixture.runtime.store().unwrap();
    let make_owner = |id| Owner {
        user: HOST.into(), workspace_id: "workspace".into(), workspace: fixture.workspace.clone(), conversation: id, actor: None,
    };
    assert!(store.process_resources.terminal_output(&make_owner(readonly), "fixture-terminal", 100).is_err());
    assert!(store.process_resources.terminal_output(&make_owner(write), "fixture-terminal", 100).is_ok());
    drop(store);
    fixture.runtime.shutdown_process_resources().unwrap();
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires native Seatbelt without an enclosing sandbox"]
async fn native_background_cancel_reaps_the_owned_process_and_suppresses_notices() {
    let fixture = Fixture::new();
    fixture.runtime.configure_host_processes(&fixture.root.join("deploy")).unwrap();
    let defaults = json!({"default_work_mode":"execute","default_permission_mode":"unrestricted"});
    let id = fixture.admit("owner", HOST, defaults.clone(), json!({}));
    let other = fixture.admit("other", HOST, defaults, json!({}));
    let started = fixture.runtime.execute_process_tool("owner", "background", "run_command", json!({
        "command":"printf '%s\\n' \"$$\"; /bin/sleep 30; printf finished",
        "timeout":40, "run_in_background":true,
    }), &[]).await.unwrap();
    assert_eq!(started["status"], "running_background", "{started}");
    let command = started["command_id"].as_str().unwrap();
    let pid = started["output"].as_str().unwrap().trim().parse::<libc::pid_t>().unwrap();
    let (owner, cancellation) = {
        let mut store = fixture.runtime.store().unwrap();
        let owner = live_owner(&store, "owner").unwrap();
        assert_eq!(owner.conversation, id);
        let foreign = live_owner(&store, "other").unwrap();
        assert_eq!(foreign.conversation, other);
        assert!(store.process_resources.cancel_background(&foreign, command).is_err());
        let cancellation = store.process_resources.cancel_background(&owner, command).unwrap();
        (owner, cancellation)
    };
    let cancelled = cancellation.finish().await.unwrap();
    assert_eq!(cancelled["data"]["status"], "cancelled", "{cancelled}");
    // Signal zero only checks whether the shell's PID still exists.
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
    let mut store = fixture.runtime.store().unwrap();
    assert!(store.process_resources.take_notices(&owner).is_empty());
    assert!(!store.process_resources.has_pending(&owner));
}

#[cfg(target_os = "macos")]
#[tokio::test]
#[ignore = "requires native Seatbelt without an enclosing sandbox"]
async fn native_command_approval_binds_single_operation() {
    use crate::approval::{ApprovalBackend, Decision};
    use std::time::Duration;

    let fixture = Fixture::new();
    fixture.runtime.configure_host_processes(&fixture.root.join("deploy")).unwrap();
    let defaults = json!({"default_work_mode":"execute","default_permission_mode":"approval"});
    let conversation = fixture.admit("approval", HOST, defaults, json!({}));
    let readonly = fixture.runtime.execute_process_tool("approval", "readonly", "run_command", json!({
        "command":"printf ready", "timeout":4,
    }), &[]).await.unwrap();
    assert_eq!(readonly["output"], "ready", "{readonly}");

    let worker = tokio::spawn({
        let runtime = fixture.runtime.clone();
        async move {
            runtime.execute_process_tool("approval", "approved", "run_command", json!({
                "command":"printf approved > approved.txt","timeout":4,
            }), &[]).await.unwrap()
        }
    });
    let principal = ApprovalPrincipal::new(HOST, "workspace").unwrap();
    let approval = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some(approval) = fixture.runtime.list_pending(&principal, Some(&conversation)).unwrap().pop() {
                break approval;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.unwrap();
    assert!(!fixture.workspace.join("approved.txt").exists());
    assert_eq!(approval.request().tool_name, "run_command");
    fixture.runtime.decide(&principal, &approval.approval_id, Decision::Approved, false).unwrap();
    let result = worker.await.unwrap();
    assert_eq!(result["success"], true, "{result}");
    assert_eq!(fs::read_to_string(fixture.workspace.join("approved.txt")).unwrap(), "approved");
}

#[cfg(target_os = "macos")]
#[tokio::test]
async fn declared_command_changes_settle_under_the_launch_actor_and_cwd() {
    let fixture = Fixture::new();
    let runtime = &fixture.runtime;
    let conversation = fixture.admit("command-task", HOST,
        json!({"default_work_mode":"execute","default_permission_mode":"unrestricted"}),
        json!({"execution_mode":"direct"}));
    let cwd = fixture.workspace.join("worktree");
    fs::create_dir(&cwd).unwrap();
    fs::write(cwd.join("one.txt"), "before").unwrap();
    {
        let mut store = runtime.store().unwrap();
        let before = store.read("workspace", &conversation).unwrap().into_raw();
        let task = store.tasks.get_mut("command-task").unwrap();
        task.version_message_id = Some("first-instruction".into());
        task.execution_root = Some(cwd.clone());
        let anchor = crate::runtime::versioning::record_start(&store, &store.tasks["command-task"], &before, 0).unwrap();
        store.tasks.get_mut("command-task").unwrap().actor_anchor = anchor;
    }
    let call = |id, args| runtime.execute_process_tool("command-task", id, "run_command", args, &[]);
    let deploy = cwd.join("deployment");
    runtime.configure_host_processes(&deploy).unwrap();
    fs::write(deploy.join("host_sandbox_policy.json"), json!({
        "macos_deny_read_paths":[cwd.join("private")],
        "macos_deny_read_regexes":[r"/restricted-[^/]+\.txt$"],
    }).to_string()).unwrap();
    for declared in ["deployment/new.txt", "private/new.txt", "restricted-new.txt", "credentials.env", "./ one.txt"] {
        let result = call("rejected", json!({
            "command":"printf unexpected > rejected.txt", "timeout":5, "modified_files":[declared],
        })).await;
        assert!(result.is_err() || result.is_ok_and(|value| value["success"] != true), "{declared}");
        assert!(!cwd.join("rejected.txt").exists(), "{declared}");
    }
    let result = call("fails", json!({
        "command":"printf after > one.txt; printf accidental > undeclared.txt; exit 3",
        "timeout":5, "modified_files":["one.txt"],
    })).await.unwrap();
    assert_eq!(result["status"], "failed", "{result}");
    assert!(result["versioning_error"].is_null(), "{result}");
    assert_eq!(fs::read_to_string(cwd.join("one.txt")).unwrap(), "after");
    assert!(!fixture.workspace.join("one.txt").exists());

    let result = call("timeout", json!({
        "command":"printf partial > timeout.txt; exec /bin/sleep 20",
        "timeout":1, "modified_files":["timeout.txt"],
    })).await.unwrap();
    assert_eq!(result["status"], "timeout", "{result}");
    assert!(result["versioning_error"].is_null(), "{result}");
    let result = call("background", json!({
        "command":"printf partial > background.txt; exec /bin/sleep 20",
        "timeout":25, "run_in_background":true, "modified_files":["background.txt"],
    })).await.unwrap();
    assert_eq!(result["status"], "running_background", "{result}");
    let archive = |actor: &str| -> Value {
        let file = fixture.root.join("data/save").join(&conversation).join("actors").join(actor).join("edits.json");
        serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
    };
    let before_exit = archive("main");
    assert_eq!(before_exit["pending"].as_object().unwrap().len(), 1);
    let cancellation = {
        let mut store = runtime.store().unwrap();
        let owner = live_owner(&store, "command-task").unwrap();
        store.tasks.get_mut("command-task").unwrap().actor_anchor = Some("later-instruction".into());
        store.tasks.get_mut("command-task").unwrap().execution_root = Some(fixture.workspace.clone());
        store.process_resources.cancel_background(&owner, result["command_id"].as_str().unwrap()).unwrap()
    };
    let result = cancellation.finish().await.unwrap();
    assert_eq!(result["data"]["status"], "cancelled", "{result}");
    let settled = archive("main");
    assert_eq!(settled["pending"], json!({}));
    let edits = settled["edits"].as_array().unwrap();
    assert_eq!(edits.iter().map(|edit| edit["path"].as_str().unwrap()).collect::<Vec<_>>(),
        ["one.txt", "timeout.txt", "background.txt"]);
    for edit in edits {
        assert_eq!(edit["root"], json!(cwd));
        assert_eq!(edit["anchor"], "first-instruction");
    }

    let child = Owner { user: HOST.into(), workspace_id: "workspace".into(), workspace: fixture.workspace.clone(),
        conversation: conversation.clone(), actor: Some("child-archive".into()) };
    let scope = Scope { owner: child, execution_root: cwd.clone(), access: SandboxAccess { write: true, network: Network::None },
        mode: ExecutionMode::Direct, approval_required: false };
    let invocation = Invocation::parse("run_command", &json!({
        "command":"printf child > child.txt", "timeout":5, "modified_files":["child.txt"],
    })).unwrap();
    let result = runtime.start_child_process(scope, invocation, None, Some("child-instruction")).unwrap().finish().await.0;
    assert_eq!(result["status"], "completed", "{result}");
    let edits = archive("child-archive");
    assert_eq!(edits["pending"], json!({}));
    assert_eq!(edits["edits"][0]["anchor"], "child-instruction");
    assert_eq!(edits["edits"][0]["root"], json!(cwd));
}

#[path = "../2026-12-04_Windows工作树路径/worktree_paths.rs"]
mod worktree_paths;

#[path = "../2026-12-22_回复分轮计时/rounds.rs"]
mod reply_rounds;

#[path = "../2026-12-29_GuidanceRounds/rounds.rs"]
mod guidance_rounds;
