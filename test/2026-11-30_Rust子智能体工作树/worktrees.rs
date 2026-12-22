use std::{fs, process::Command};

use tokio::sync::watch;
use uuid::Uuid;

use crate::{
    runtime::{ModelConfig, Runtime},
    sub_agents::execution::{Create, Stop},
};

use super::*;

const PARENT: &str = "conv_worktree_parent";
const OTHER: &str = "conv_worktree_other";
const WORKSPACE: &str = "fixture";

struct Fixture {
    directory: PathBuf,
    data: PathBuf,
    parent: Parent,
    runtime: Runtime,
    children: SubAgents,
    model: ModelConfig,
}

impl Fixture {
    fn new() -> Self {
        let directory =
            std::env::temp_dir().join(format!("astrion-child-worktree-{}", Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let directory = directory.canonicalize().unwrap();
        let root = directory.join("repo");
        fs::create_dir(&root).unwrap();
        git(&root, &["init", "-b", "main"]);
        fs::write(root.join("source.txt"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
        git(&root, &["add", "source.txt"]);
        git(&root, &["commit", "-m", "initial"]);
        let data = directory.join("data");
        let runtime = Runtime::open(&data).unwrap();
        runtime.bind_workspace(WORKSPACE, &root).unwrap();
        let mut database = Database::open(&data.join("conversations").join(WORKSPACE)).unwrap();
        for id in [PARENT, OTHER] {
            database
                .save(
                    &json!({"id":id,"messages":[],"metadata":{"git_worktree_enabled":true,
                "work_mode":"execute","permission_mode":"unrestricted","workspace_path":root}}),
                    &json!({"id":id}),
                )
                .unwrap();
        }
        let children = SubAgents::new(&data, runtime.clone());
        // Keep the fixture offline while exercising the actual creation and switching transactions.
        children.execution.shutting_down.store(true, std::sync::atomic::Ordering::Release);
        let runtime = runtime.with_sub_agents(children.clone());
        let parent = Parent {
            workspace_id: WORKSPACE.into(),
            root,
            conversation_id: PARENT.into(),
        };
        let model = ModelConfig::fixed(
            "http://127.0.0.1:1/chat/completions".into(),
            None,
            "fixture".into(),
        );
        Self {
            directory,
            data,
            parent,
            runtime,
            children,
            model,
        }
    }

    fn create(&self, args: Value, source: Option<&Path>) -> Result<Value, String> {
        let metadata = self.children.parent_worktree(&self.parent).unwrap();
        self.children.create(
            &self.parent,
            Create {
                remote: None,
                model: &self.model,
                owner: "host",
                access: ParentAccess {
                    limited: false,
                    direct: false,
                    unrestricted: true,
                },
                execution_root: source,
                reasoning_effort: None,
                metadata: &metadata,
                authorize_worktree: &|directory, _| {
                    if directory.starts_with(&self.parent.root) {
                        Ok(())
                    } else {
                        Err("unauthorized external checkout".into())
                    }
                },
                args: &args,
            },
        )
    }

    fn record(&self, name: &str) -> (String, Value) {
        self.children.registry.document().unwrap()["tasks"]
            .as_object()
            .unwrap()
            .iter()
            .find(|(_, record)| record["name"] == name)
            .map(|(id, record)| (id.clone(), record.clone()))
            .unwrap()
    }

    fn change_main(
        &self,
        id: &str,
        target: Option<Target>,
    ) -> Result<Value, crate::runtime::RuntimeError> {
        self.runtime.change_worktree(WORKSPACE, id, target)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", crate::project_git::runner::NULL_DEVICE)
        .env("GIT_AUTHOR_NAME", "Fixture")
        .env("GIT_AUTHOR_EMAIL", "fixture@local.invalid")
        .env("GIT_COMMITTER_NAME", "Fixture")
        .env("GIT_COMMITTER_EMAIL", "fixture@local.invalid")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn args(name: &str, access: &str) -> Value {
    json!({"name":name,"summary":"fixture","task":"fixture","access_level":access,"intelligence":"same"})
}

fn create_target(branch: &str, carry: bool) -> Value {
    json!({"action":"create","branch_name":branch,"start_ref":"HEAD","include_uncommitted":carry})
}

fn enter_target(directory: &Path) -> Target {
    Target::Enter {
        directory: Some(directory.to_owned()),
        branch_name: None,
    }
}

#[test]
fn omitted_selection_keeps_working_dir_and_explicit_follow_starts_in_parent_root() {
    let fixture = Fixture::new();
    let mut default = args("default", "workspace_write");
    default["working_dir"] = json!("requested");
    let default = fixture.create(default, None).unwrap();
    assert_eq!(
        default["worktree"]["directory"],
        json!(fixture.parent.root.join("requested"))
    );

    let mut explicit = args("explicit", "sandbox_write");
    explicit["working_dir"] = json!("requested");
    explicit["worktree"] = json!({"action":"follow"});
    let explicit = fixture.create(explicit, None).unwrap();
    assert_eq!(
        explicit["worktree"]["directory"],
        json!(fixture.parent.root)
    );
    assert_eq!(
        explicit["working_dir"],
        json!(fixture.parent.root.join("requested"))
    );

    let mut restricted = args("restricted", "working_dir_write");
    restricted["working_dir"] = json!(".");
    for target in [json!({"action":"follow"}), create_target("attempt", false)] {
        restricted["worktree"] = target;
        let error = fixture.create(restricted.clone(), None).unwrap_err();
        assert!(error.contains("请省略 worktree 参数"), "{error}");
    }
    restricted.as_object_mut().unwrap().remove("worktree");
    let restricted = fixture.create(restricted, None).unwrap();
    assert_eq!(restricted["access_level"], "working_dir_write");
    assert!(restricted.get("worktree").is_none());

    let metadata = json!({"git_worktree_enabled":false});
    let parent = ParentAccess {
        limited: false,
        direct: false,
        unrestricted: true,
    };
    assert!(
        Request::parse(
            &create_target("attempt", false),
            &metadata,
            Access::Workspace,
            parent
        )
        .is_err()
    );
    let limited = ParentAccess {
        limited: true,
        ..parent
    };
    assert!(
        Request::parse(
            &create_target("attempt", false),
            &json!({"git_worktree_enabled":true}),
            Access::Workspace,
            limited
        )
        .is_err()
    );
    assert!(git(&fixture.parent.root, &["branch", "--list", "attempt"]).is_empty());
    assert!(
        crate::sub_agents::protocol::main_schemas(false)[0]["function"]["parameters"]["properties"]
            ["worktree"]
            .is_null()
    );
    assert!(
        crate::sub_agents::protocol::main_schemas(true)[0]["function"]["parameters"]["properties"]
            ["worktree"]
            .is_object()
    );
}

#[test]
fn dispatch_copies_actual_parent_tree_and_idle_reservation_survives_restart() {
    let fixture = Fixture::new();
    let state = fixture
        .change_main(
            PARENT,
            Some(parse_target(&create_target("parent-task", false)).unwrap()),
        )
        .unwrap();
    let parent_tree = PathBuf::from(state["state"]["directory"].as_str().unwrap());
    fs::write(parent_tree.join("parent-only.txt"), "new parent commit").unwrap();
    git(&parent_tree, &["add", "parent-only.txt"]);
    git(&parent_tree, &["commit", "-m", "parent-only commit"]);
    fs::write(
        parent_tree.join("source.txt"),
        "one\nstaged\nthree\nfour\nfive\n",
    )
    .unwrap();
    git(&parent_tree, &["add", "source.txt"]);
    fs::write(
        parent_tree.join("source.txt"),
        "one\nstaged\nthree\nunstaged\nfive\n",
    )
    .unwrap();
    fs::write(parent_tree.join("untracked.txt"), "only in parent tree").unwrap();

    let mut create = args("working", "sandbox_write");
    create["worktree"] = create_target("child-task", true);
    let result = fixture.create(create, Some(&parent_tree)).unwrap();
    let child_tree = PathBuf::from(result["worktree"]["directory"].as_str().unwrap());
    assert_eq!(result["worktree"]["mode"], "independent");
    assert_eq!(result["worktree"]["branch"], "child-task");
    assert_eq!(
        git(&child_tree, &["rev-parse", "HEAD"]),
        git(&parent_tree, &["rev-parse", "HEAD"])
    );
    assert_ne!(
        git(&child_tree, &["rev-parse", "HEAD"]),
        git(&fixture.parent.root, &["rev-parse", "HEAD"])
    );
    assert_eq!(
        git(&child_tree, &["diff", "--cached"]),
        git(&parent_tree, &["diff", "--cached"])
    );
    assert_eq!(git(&child_tree, &["diff"]), git(&parent_tree, &["diff"]));
    assert_eq!(
        fs::read_to_string(child_tree.join("untracked.txt")).unwrap(),
        "only in parent tree"
    );
    assert!(fs::read_to_string(parent_tree.join("untracked.txt")).is_ok());
    assert!(!fixture.parent.root.join("untracked.txt").exists());

    let (id, record) = fixture.record("working");
    let reopened = SubAgents::new(&fixture.data, fixture.runtime.clone());
    assert!(reopened.occupies_worktree(&child_tree).unwrap());
    assert_eq!(
        fixture
            .change_main(OTHER, Some(enter_target(&child_tree)))
            .unwrap_err()
            .status,
        409
    );
    assert!(fixture.change_main(PARENT, None).is_ok());
    let mut context = Context::load(&reopened.registry, &id).unwrap();
    let frozen = context.messages()[0]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(frozen.contains("child-task"));
    assert!(frozen.contains(tools::ENTER));
    assert!(frozen.contains(tools::EXIT));
    assert!(frozen.contains(&child_tree.display().to_string()));
    let mut working = record.clone();
    assert!(
        reopened
            .apply_parent_worktree(&fixture.parent, &mut working, &mut context)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        ChildScope::bind(
            object(&working).unwrap(),
            WORKSPACE,
            &fixture.parent.root,
            &fixture.data
        )
        .unwrap()
        .execution_root(),
        child_tree
    );
    let retained = child_tree.with_file_name("moved-child-tree");
    fs::rename(&child_tree, &retained).unwrap();
    assert!(
        ChildScope::bind(
            object(&working).unwrap(),
            WORKSPACE,
            &fixture.parent.root,
            &fixture.data
        )
        .is_err()
    );
    fs::rename(&retained, &child_tree).unwrap();

    assert_eq!(
        fixture
            .children
            .stop_named(&fixture.parent, &json!({"name":"working"}), true)
            .unwrap()["status"],
        "terminated"
    );
    assert!(!reopened.occupies_worktree(&child_tree).unwrap());
    assert!(
        fixture
            .change_main(OTHER, Some(enter_target(&child_tree)))
            .is_ok()
    );
    assert!(child_tree.join("untracked.txt").is_file());
}

#[test]
fn self_switches_persist_tool_receipts_and_rejoin_the_latest_parent_checkout() {
    let fixture = Fixture::new();
    fixture
        .create(args("switcher", "sandbox_write"), None)
        .unwrap();
    let (id, _) = fixture.record("switcher");
    let (sender, _receiver) = watch::channel(Stop::Continue);
    fixture
        .children
        .parent_state(PARENT)
        .unwrap()
        .lock()
        .unwrap()
        .workers
        .insert(id.clone(), sender);
    let mut context = Context::load(&fixture.children.registry, &id).unwrap();
    let frozen = context.messages()[0].clone();
    context.document["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "role":"assistant","tool_calls":[{"id":"mixed-enter"},{"id":"mixed-write"}]
        }));
    assert!(
        fixture
            .children
            .switch_child_worktree(
                &fixture.parent,
                &id,
                &mut context,
                "mixed-enter",
                tools::ENTER,
                &json!({"target": create_target("mixed-tree", false)})
            )
            .is_err()
    );
    assert!(git(&fixture.parent.root, &["branch", "--list", "mixed-tree"]).is_empty());
    context.tool_result("mixed-enter", json!({"success":false}));
    context.tool_result("mixed-write", json!({"success":true}));
    context.document["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"role":"assistant","tool_calls":[{"id":"enter-calls"}]}));
    let (entered, scope) = fixture
        .children
        .switch_child_worktree(
            &fixture.parent,
            &id,
            &mut context,
            "enter-calls",
            tools::ENTER,
            &json!({"target":create_target("self-tree", false)}),
        )
        .unwrap();
    let independent = scope.execution_root().to_owned();
    assert_eq!(entered["state"]["mode"], "independent");
    assert!(fixture.children.occupies_worktree(&independent).unwrap());
    assert_eq!(
        context.messages().last().unwrap()["tool_call_id"],
        "enter-calls"
    );

    let written = scope
        .write(
            &fixture.runtime,
            &fixture.data,
            None,
            "write-relative",
            "write_file",
            json!({"file_path":"child-write.txt","content":"isolated write"}),
            &[],
        )
        .unwrap();
    assert_eq!(written["success"], true, "{written}");
    assert_eq!(
        fs::read_to_string(independent.join("child-write.txt")).unwrap(),
        "isolated write"
    );
    assert!(!fixture.parent.root.join("child-write.txt").exists());
    let (process, child_root) = scope.process_scope(&id).unwrap();
    assert_eq!(process.execution_root, independent);
    assert_eq!(process.mode, ExecutionMode::Sandbox);
    assert!(child_root.is_none());

    let parent = fixture
        .change_main(
            PARENT,
            Some(parse_target(&create_target("latest-parent", false)).unwrap()),
        )
        .unwrap();
    let latest = PathBuf::from(parent["state"]["directory"].as_str().unwrap());
    assert!(
        fixture
            .children
            .child_worktree_at_safe_point(&fixture.parent, &id, &mut context)
            .unwrap()
            .is_none()
    );
    context.document["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"role":"assistant","tool_calls":[{"id":"exit-calls"}]}));
    let (_, scope) = fixture
        .children
        .switch_child_worktree(
            &fixture.parent,
            &id,
            &mut context,
            "exit-calls",
            tools::EXIT,
            &json!({}),
        )
        .unwrap();
    assert_eq!(scope.execution_root(), latest);
    assert!(!fixture.children.occupies_worktree(&independent).unwrap());
    assert!(
        fixture
            .change_main(OTHER, Some(enter_target(&independent)))
            .is_ok()
    );
    let stored = Context::load(&fixture.children.registry, &id).unwrap();
    assert_eq!(stored.messages()[0], frozen);
    assert_eq!(
        stored.messages().last().unwrap()["tool_call_id"],
        "exit-calls"
    );
    let (_, record) = fixture.record("switcher");
    assert_eq!(record["rust_worktree"]["mode"], "follow");
    assert_eq!(record["execution_root"], json!(latest));
}

#[test]
fn child_has_no_implicit_authority_from_parent_external_checkout() {
    let fixture = Fixture::new();
    let external = fixture.directory.join("external");
    git(
        &fixture.parent.root,
        &[
            "worktree",
            "add",
            "-b",
            "external-branch",
            external.to_str().unwrap(),
        ],
    );
    fixture
        .change_main(PARENT, Some(enter_target(&external)))
        .unwrap();
    let mut request = args("follow-external", "sandbox_write");
    request["worktree"] = json!({"action":"follow"});
    assert!(
        fixture
            .create(request, Some(&external))
            .unwrap_err()
            .contains("unauthorized external")
    );

    // The dispatching parent's already-bound checkout can still be a copy source.
    fs::write(
        external.join("from-parent.txt"),
        "externally selected worktree",
    )
    .unwrap();
    let mut request = args("copied", "workspace_write");
    request["worktree"] = create_target("copied-external", true);
    let copied = fixture.create(request, Some(&external)).unwrap();
    let copied = PathBuf::from(copied["worktree"]["directory"].as_str().unwrap());
    assert!(copied.starts_with(&fixture.parent.root));
    assert!(copied.join("from-parent.txt").is_file());
}

#[test]
fn failed_dispatch_releases_the_prepared_checkout_and_can_retry() {
    let fixture = Fixture::new();
    fixture.children.execution.shutting_down.store(false, std::sync::atomic::Ordering::Release);
    let managed = fixture.parent.root.join(".astrion/worktrees");
    let mut request = args("retryable", "workspace_write");
    request["worktree"] = create_target("retry-clean", false);
    let error = fixture.create(request.clone(), None).unwrap_err();
    assert!(error.contains("无法启动子智能体执行器"), "{error}");
    assert!(
        fixture.children.registry.document().unwrap()["tasks"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    assert!(fs::read_dir(&managed).unwrap().next().is_none());
    assert!(git(&fixture.parent.root, &["branch", "--list", "retry-clean"]).is_empty());

    fixture.children.execution.shutting_down.store(true, std::sync::atomic::Ordering::Release);
    assert!(fixture.create(request, None).unwrap()["worktree"]["directory"].is_string());
}

#[test]
fn failed_switch_keeps_current_occupation_and_preserves_only_the_dirty_checkout() {
    let fixture = Fixture::new();
    let mut initial = args("switcher", "workspace_write");
    initial["worktree"] = create_target("original", false);
    let result = fixture.create(initial, None).unwrap();
    let original = PathBuf::from(result["worktree"]["directory"].as_str().unwrap());
    let (id, _) = fixture.record("switcher");
    let (sender, _receiver) = watch::channel(Stop::Continue);
    fixture
        .children
        .parent_state(PARENT)
        .unwrap()
        .lock()
        .unwrap()
        .workers
        .insert(id.clone(), sender);
    let db = fixture.children.registry.connect(true).unwrap().unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_switch BEFORE UPDATE OF record ON child_task
        BEGIN SELECT RAISE(ABORT, 'injected switch failure'); END;",
    )
    .unwrap();

    let mut context = Context::load(&fixture.children.registry, &id).unwrap();
    let mut switch = |branch: &str, carry| {
        context.document["messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "role":"assistant","tool_calls":[{"id":branch}]
            }));
        let error = fixture
            .children
            .switch_child_worktree(
                &fixture.parent,
                &id,
                &mut context,
                branch,
                tools::ENTER,
                &json!({"target":create_target(branch, carry)}),
            )
            .err()
            .unwrap();
        assert!(error.contains("injected switch failure"), "{error}");
        assert_eq!(context.document["execution_root"], json!(original));
        assert_eq!(context.messages().last().unwrap()["role"], "assistant");
        assert!(fixture.children.occupies_worktree(&original).unwrap());
        context.tool_result(branch, json!({"success":false}));
        error
    };
    switch("failed-clean", false);
    assert!(git(&fixture.parent.root, &["branch", "--list", "failed-clean"]).is_empty());

    fs::write(original.join("source.txt"), "change to carry\n").unwrap();
    let error = switch("failed-dirty", true);
    assert!(
        error.contains("failed-dirty") && error.contains("工作树中有修改"),
        "{error}"
    );
    let service = Worktree::new(&fixture.parent.root).unwrap();
    let dirty = service
        .prepare(
            Target::Enter {
                branch_name: Some("failed-dirty".into()),
                directory: None,
            },
            &fixture.parent.root,
            "execute",
            "approval",
        )
        .unwrap();
    assert!(
        !fixture
            .children
            .occupies_worktree(&dirty.directory)
            .unwrap()
    );
    assert_eq!(
        fs::read_to_string(dirty.directory.join("source.txt")).unwrap(),
        "change to carry\n"
    );
    let managed = fixture.parent.root.join(".astrion/worktrees");
    assert!(fs::read_dir(managed).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".carry-")
    }));
    assert_eq!(
        fixture.record("switcher").1["execution_root"],
        json!(original)
    );
    let stored = Context::load(&fixture.children.registry, &id).unwrap();
    assert_eq!(stored.messages().len(), 2);
    assert_eq!(stored.messages()[0]["role"], "system");
    assert!(crate::message_origin::is_initial(&stored.messages()[1]));
}

#[path = "../2026-12-20_子智能体父对话锁/worktrees.rs"]
mod parent_isolation;
