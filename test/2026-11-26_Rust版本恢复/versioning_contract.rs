use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use serde_json::{Value, json};
use tokio::sync::oneshot;
use tower::ServiceExt;
use uuid::Uuid;

use super::{
    INPUTS,
    actor::ActorCapture,
    browser_router, files, host_token_router, integration, mutation_router, open_data_directory,
    transaction::{self, FileState, Scope, Transaction},
};
use crate::{
    legacy::LegacyDocument,
    project_git::runner::Git,
    runtime::{
        ModelConfig, Runtime, Status, TaskAdmission,
        store::{Task, TaskStart},
        verify_workspace_binding,
    },
    sub_agents::{Create, Parent, ParentAccess, SubAgents},
    workspace_catalog::RegisteredWorkspace,
    worktree::Target,
};

const ID: &str = "conv_version_fixture";
const OTHER: &str = "conv_other_version_fixture";
const WORKSPACE: &str = "version_fixture";

struct Fixture {
    root: PathBuf,
    data: PathBuf,
    work: PathBuf,
    runtime: Runtime,
}

impl Fixture {
    fn new() -> Self {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../test/2026-11-26_Rust版本恢复")
            .join(format!("fixture_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let work = root.join("workspace");
        let data = root.join("data");
        fs::create_dir(&work).unwrap();
        let runtime = Runtime::open(&data).unwrap();
        runtime.bind_workspace(WORKSPACE, &work).unwrap();
        Self {
            root,
            data,
            work,
            runtime,
        }
    }

    fn insert(&self, id: &str, versioning: Value, messages: Vec<Value>) {
        let raw = json!({"id":id,"title":"Now","messages":messages,"metadata":{
            "project_path":self.work,"frozen_system_prompt":"Original frozen prompt","work_mode":"execute","permission_mode":"approval",
            "model_key":"current/model","versioning":versioning
        }});
        self.runtime
            .store()
            .unwrap()
            .persist(WORKSPACE, LegacyDocument::from_value(raw).unwrap(), true)
            .unwrap();
    }

    fn record_dir(&self) -> PathBuf {
        self.data.join("save").join(ID)
    }

    fn conversation_file(&self) -> PathBuf {
        self.data
            .join("conversations")
            .join(WORKSPACE)
            .join(format!("{ID}.json"))
    }

    fn document(&self, id: &str) -> Value {
        self.runtime
            .store()
            .unwrap()
            .read(WORKSPACE, id)
            .unwrap()
            .into_raw()
    }

    fn router(&self) -> Router {
        browser_router(self.runtime.clone())
            .merge(host_token_router(self.runtime.clone()))
            .merge(mutation_router(self.runtime.clone()))
            .layer(Extension(RegisteredWorkspace {
                id: WORKSPACE.into(),
                path: self.work.clone(),
                label: "Fixture".into(),
            }))
    }

    fn write_rows(&self, rows: &[Value]) {
        fs::create_dir_all(self.record_dir().join("snapshots")).unwrap();
        fs::write(
            self.record_dir().join(INPUTS),
            files::encode_rows(rows).unwrap(),
        )
        .unwrap();
    }

    fn legacy_shallow(&self) {
        self.insert(
            ID,
            json!({"enabled":true,"backup_mode":"shallow","tracking_mode":"conversation_only"}),
            vec![message("before"), message("after")],
        );
        self.write_rows(&[
            json!({"seq":0,"message_index":-1,"tracking_mode":"conversation_only"}),
            json!({"seq":"1","message_index":0,"snapshot_file":"snapshots\\1.json","tracking_mode":"conversation_only"}),
            json!({"seq":2,"message_index":1,"snapshot_file":"snapshots/2.json","tracking_mode":"conversation_only"}),
        ]);
        fs::write(self.record_dir().join("snapshots/1.json"), json!({
            "title":"At checkpoint","shallow_message_id":"before","messages":[message("before")],
            "metadata":{"model_key":"earlier/model","frozen_system_prompt":"Obsolete prompt","project_path":"/foreign"}
        }).to_string()).unwrap();
        fs::write(
            self.record_dir().join("snapshots/2.json"),
            json!({"messages":[message("after")],"shallow_message_id":"after"}).to_string(),
        )
        .unwrap();
        let shallow = self.record_dir().join("shallow_backups");
        fs::create_dir(&shallow).unwrap();
        let keep = "1111111111111111@v1";
        let removed = "2222222222222222@v1";
        fs::write(shallow.join(keep), [0, 255, 10]).unwrap();
        fs::write(shallow.join(removed), b"formerly removed").unwrap();
        fs::write(shallow.join("state.jsonl"), files::encode_rows(&[
            json!({"message_id":"before","tracked_file_backups":{"result.bin":{"backup_file_name":null,"version":1}}}),
            json!({"message_id":"before","tracked_file_backups":{
                "result.bin":{"backup_file_name":keep,"version":1},
                "recreated.txt":{"backup_file_name":null,"version":1},
                "nested/removed.txt":{"backup_file_name":removed,"version":1}
            },"future_field":"retained"}),
            json!({"message_id":"after","tracked_file_backups":{}}),
        ]).unwrap()).unwrap();
        fs::write(self.work.join("result.bin"), b"latest bytes").unwrap();
        fs::write(self.work.join("recreated.txt"), b"created later").unwrap();
        fs::write(self.work.join("untracked.txt"), b"untouched").unwrap();
    }

    fn admit(&self, id: &str, input: &str) -> String {
        let mut store = self.runtime.store().unwrap();
        let model = ModelConfig::fixed("http://127.0.0.1:1".into(), None, "fixture".into());
        self.runtime
            .admit_task(
                &mut store,
                WORKSPACE,
                &json!({"conversation_id":id,"message":input}),
                &model,
                TaskAdmission {
                    first_submission: None,
                    exclusive_workspace: false,
                    title: None,
                    metadata: None,
                    new_conversation_id: None,
                    user_message_metadata: None,
                    tools: Arc::new(self.runtime.tools.clone()),
                },
                None,
            )
            .unwrap()
            .task_id
    }

    fn write_as_main(&self, task_id: &str, root: &Path, path: &str, content: &[u8]) {
        let capture = ActorCapture::for_main(&self.runtime.store().unwrap(), task_id)
            .unwrap()
            .expect("versioning enabled");
        let pending = capture.begin(root, &[path.to_owned()]).unwrap();
        fs::write(root.join(path), content).unwrap();
        pending.finish().unwrap();
    }

    fn finish_main(&self, task: &str) {
        let mut store = self.runtime.store().unwrap();
        store.finish(task, Ok(vec![])).unwrap();
        integration::record_finished(&store, task).unwrap();
    }

    async fn prepare_child_edit(
        &mut self,
        parent_root: &Path,
        worktree: Value,
    ) -> ChildEdit {
        let children = SubAgents::new(&self.data, self.runtime.clone());
        self.runtime = self.runtime.clone().with_sub_agents(children.clone());
        let parent = Parent {
            workspace_id: WORKSPACE.into(),
            root: self.work.clone(),
            conversation_id: ID.into(),
        };
        let name = "fixture-child";
        let result = children
            .create(
                &parent,
                Create {
                    remote: None,
                    model: &ModelConfig::fixed(
                        "http://127.0.0.1:1/chat/completions".into(),
                        None,
                        "fixture".into(),
                    ),
                    access: ParentAccess {
                        limited: false,
                        direct: false,
                        unrestricted: true,
                    },
                    owner: "host",
                    execution_root: (parent_root != self.work).then_some(parent_root),
                    reasoning_effort: None,
                    metadata: &self.document(ID)["metadata"],
                    authorize_worktree: &|directory, _| {
                        directory.starts_with(&parent.root).then_some(()).ok_or_else(|| {
                            "fixture only authorizes managed worktrees".into()
                        })
                    },
                    args: &json!({"name":name,"summary":"Edit fixture files","task":"Edit fixture files",
                        "working_dir":"child-working","access_level":"workspace_write",
                        "intelligence":"same","worktree":worktree}),
                },
            )
            .unwrap();
        assert_eq!(result["success"], true, "{result}");
        let actors = children.list_actors(&parent).unwrap();
        assert_eq!(actors.len(), 1);
        let actor = actors[0]["id"].as_str().unwrap().to_owned();
        let rows = children.list_child_checkpoints(&parent, &actor).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        let anchor = row["actor_anchor"].as_str().unwrap();
        let capture = ActorCapture::for_child(&self.runtime, WORKSPACE, ID, &actor, anchor)
            .unwrap()
            .expect("versioning enabled");

        // Creation synchronously saves the checkpoint. Stop before the fixture's
        // current-thread runtime first polls the model worker.
        children.stop_named(&parent, &json!({"name":name}), false).unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if children.reserve_versioning_recovery(&parent).is_ok() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("child worker relinquishes its restore lease");
        children
            .ack_notices(&parent, &children.pending_notices(&parent).unwrap())
            .unwrap();

        ChildEdit {
            actor,
            seq: row["seq"].as_u64().unwrap(),
            root: PathBuf::from(row["execution_root"].as_str().unwrap()),
            capture,
        }
    }

    fn hold(&self, id: &str, message: &str, created_at: f64) -> String {
        let task_id = Uuid::new_v4().to_string();
        let (sender, _cancel) = oneshot::channel();
        let task = Task::new(
            TaskStart {
                id: task_id.clone(),
                created_at,
                message: message.into(),
                model_key: None,
                message_source: None,
            },
            WORKSPACE,
            id.into(),
            sender,
        );
        self.runtime.store().unwrap().register_task(task);
        task_id
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

struct ChildEdit {
    actor: String,
    seq: u64,
    root: PathBuf,
    capture: ActorCapture,
}

impl ChildEdit {
    fn write(&self, changes: &[(&str, &[u8])]) {
        let paths = changes.iter().map(|(path, _)| (*path).to_owned()).collect::<Vec<_>>();
        let pending = self.capture.begin(&self.root, &paths).unwrap();
        for (path, content) in changes {
            fs::write(self.root.join(path), content).unwrap();
        }
        pending.finish().unwrap();
    }

    fn restore_request(&self) -> Value {
        json!({"seq":self.seq,"actor_id":self.actor,"tracking_mode":"workspace_and_conversation"})
    }
}

fn message(text: &str) -> Value {
    json!({"role":"user","content":text,"message_id":text})
}

async fn request(
    fixture: &Fixture,
    method: &str,
    id: &str,
    suffix: &str,
    body: Value,
    expected: StatusCode,
) -> Value {
    let path = format!("/api/conversations/{id}/versioning{suffix}");
    let response = fixture
        .router()
        .oneshot(
            Request::builder()
                .uri(path)
                .method(method)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let data: Value = serde_json::from_slice(
        &to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(status, expected, "{data}");
    assert_eq!(data["success"], expected.is_success());
    data
}

#[tokio::test]
async fn web_creation_applies_default_flag_and_ignores_retired_backup_mode() {
    let f = Fixture::new();
    let workspace = RegisteredWorkspace {
        id: WORKSPACE.into(),
        path: f.work.clone(),
        label: "Fixture".into(),
    };
    let preferences = f.data.join("personalization.json");
    let create = || {
        f.runtime
            .create_web_conversation(&workspace, Default::default())
            .unwrap()["conversation_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    fs::write(
        &preferences,
        json!({"versioning_enabled_by_default":false,"versioning_backup_mode":"full"}).to_string(),
    )
    .unwrap();
    let off = create();
    assert!(f.document(&off)["metadata"]["versioning"].is_null());
    assert!(!f.data.join("save").join(&off).exists());

    fs::write(&preferences, "{}").unwrap();
    let shallow = create();
    let config = f.document(&shallow)["metadata"]["versioning"].clone();
    assert_eq!(config["enabled"], true);
    assert!(config.get("backup_mode").is_none());
    assert_eq!(config["tracking_mode"], "conversation_only");
    assert!(
        f.data
            .join("save")
            .join(&shallow)
            .join("snapshots/0.json")
            .is_file()
    );

    fs::write(
        &preferences,
        json!({"versioning_enabled_by_default":true,"versioning_backup_mode":"full"}).to_string(),
    )
    .unwrap();
    fs::write(f.work.join("notes.txt"), b"present before the chat\n").unwrap();
    let legacy_preference = create();
    let config = f.document(&legacy_preference)["metadata"]["versioning"].clone();
    assert_eq!(config["enabled"], true);
    assert!(config.get("backup_mode").is_none());
    assert_eq!(config["tracking_mode"], "conversation_only");
    assert_eq!(config["last_input_seq"], 0);
    assert!(
        !f.data
            .join("save")
            .join(&legacy_preference)
            .join("git")
            .exists()
    );

    fs::write(f.work.join("notes.txt"), b"edited outside the tool\n").unwrap();
    request(
        &f,
        "POST",
        &legacy_preference,
        "/restore",
        json!({"seq":0}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        fs::read(f.work.join("notes.txt")).unwrap(),
        b"edited outside the tool\n"
    );
    assert_eq!(f.document(&legacy_preference)["messages"], json!([]));
}

#[tokio::test]
async fn web_creation_returns_the_durable_id_when_initial_backup_fails() {
    let f = Fixture::new();
    let workspace = RegisteredWorkspace {
        id: WORKSPACE.into(),
        path: f.work.clone(),
        label: "Fixture".into(),
    };
    fs::write(f.data.join("save"), b"obstruct backup directory").unwrap();
    let result = f
        .runtime
        .create_web_conversation(&workspace, Default::default())
        .unwrap();
    assert_eq!(result["success"], true);
    assert!(
        result["versioning_error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    let id = result["conversation_id"].as_str().unwrap();
    assert_eq!(f.document(id)["messages"], json!([]));
    assert!(f.document(id)["metadata"]["versioning"].is_null());
}

#[tokio::test]
async fn admission_immediately_records_a_before_checkpoint_and_failed_file_edits_can_be_rewound() {
    let f = Fixture::new();
    let prefix = message("previous message");
    f.insert(ID, Value::Null, vec![prefix.clone()]);
    let options = json!({"enabled":true,"mode":"overwrite"});
    let enabled = request(
        &f,
        "POST",
        "version_fixture",
        "",
        options.clone(),
        StatusCode::OK,
    )
    .await;
    assert_eq!(enabled["data"]["last_input_seq"], 0);
    request(&f, "POST", ID, "", options, StatusCode::OK).await;
    let baseline: Value =
        serde_json::from_slice(&fs::read(f.record_dir().join("snapshots/0.json")).unwrap())
            .unwrap();
    assert!(baseline.get("messages").is_none());
    assert_eq!(baseline["rust_message_revision"]["count"], 1);
    assert_eq!(baseline["run_status"], "initial");

    let task_id = f.admit(ID, "edit tracked files");
    let document = f.document(ID);
    let input = document["messages"].as_array().unwrap().last().unwrap();
    assert_eq!(input["content"], "edit tracked files");
    let running = request(&f, "GET", ID, "/checkpoints/1", Value::Null, StatusCode::OK).await;
    assert_eq!(running["data"]["actor_anchor"], input["message_id"]);
    assert_eq!(running["data"]["run_status"], "running");
    assert_eq!(running["data"]["boundary"], "before");
    assert_eq!(running["data"]["execution_root"], json!(f.work));
    assert_eq!(running["data"]["message_index"], 1);
    request(
        &f,
        "POST",
        ID,
        "",
        json!({"enabled":false}),
        StatusCode::CONFLICT,
    )
    .await;
    request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1}),
        StatusCode::CONFLICT,
    )
    .await;

    fs::write(f.work.join("notes.txt"), b"old\n").unwrap();
    f.write_as_main(&task_id, &f.work, "notes.txt", b"new\n");
    {
        let mut store = f.runtime.store().unwrap();
        store
            .finish(&task_id, Err("model failed after edit".into()))
            .unwrap();
        integration::record_finished(&store, &task_id).unwrap();
    }
    let finished = request(&f, "GET", ID, "/checkpoints/1", Value::Null, StatusCode::OK).await;
    assert_eq!(finished["data"]["run_status"], "failed");
    assert_eq!(finished["data"]["actor_anchor"], input["message_id"]);
    assert_eq!(finished["data"]["files"][0]["path"], "notes.txt");
    assert_eq!(finished["data"]["files"][0]["deletions"], 1);
    assert_eq!(finished["data"]["files"][0]["insertions"], 1);
    let restored = request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1,"actor_id":"main",
        "tracking_mode":"workspace_and_conversation"}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(fs::read(f.work.join("notes.txt")).unwrap(), b"old\n");
    assert_eq!(f.document(ID)["messages"], json!([prefix]));
    assert_eq!(
        f.document(ID)["metadata"]["versioning"]["last_input_seq"],
        0
    );
    request(
        &f,
        "GET",
        ID,
        "/checkpoints/1",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    assert!(!f.record_dir().join("snapshots/1.json").exists());
    assert_eq!(restored["data"]["files"][0]["path"], "notes.txt");
    assert!(
        f.work
            .join(restored["data"]["report_path"].as_str().unwrap())
            .is_file()
    );
    request(&f, "POST", ID, "", json!({"enabled":false}), StatusCode::OK).await;
    let listed = request(&f, "GET", ID, "/checkpoints", Value::Null, StatusCode::OK).await;
    assert_eq!(listed["data"]["items"], json!([]));
    assert!(f.record_dir().join("snapshots/0.json").is_file());
}

#[tokio::test]
async fn consumed_guidance_starts_each_instruction_before_its_own_message() {
    let f = Fixture::new();
    f.insert(ID, json!({"enabled":true}), vec![]);
    let task = f.admit(ID, "first instruction");
    f.write_as_main(&task, &f.work, "first.txt", b"first");
    {
        let mut store = f.runtime.store().unwrap();
        store.update_agent_metadata(WORKSPACE, ID, |metadata| {
            metadata["runtime_message_queue"]["guidance"] = json!([{"text":"second instruction"},{"text":"third instruction"}]);
        }).unwrap();
        store.tasks.get_mut(&task).unwrap().guidance_count = 2;
    }
    let preceding = json!({"role":"assistant","content":"first response"});
    f.runtime.guidance_after_response(&task, Some(preceding)).await.unwrap();
    f.write_as_main(&task, &f.work, "third.txt", b"third");
    f.finish_main(&task);
    let third = request(&f, "GET", ID, "/checkpoints/3", Value::Null, StatusCode::OK).await;
    assert_eq!(third["data"]["message"], "third instruction");
    assert_eq!(third["data"]["files"][0]["path"], "third.txt");
    request(&f, "POST", ID, "/restore", json!({"seq":3,"tracking_mode":"workspace_and_conversation"}), StatusCode::OK).await;
    let raw = f.document(ID);
    let history = raw["messages"].as_array().unwrap();
    assert_eq!(history.last().unwrap()["metadata"]["runtime_guidance_original"], "second instruction");
    assert!(f.work.join("first.txt").exists());
    assert!(!f.work.join("third.txt").exists());
}

#[tokio::test]
async fn restoring_before_an_instruction_uses_its_historical_worktree() {
    let f = Fixture::new();
    Git::new(&f.work).read(["init", "--template="]).unwrap();
    fs::write(f.work.join("notes.txt"), b"baseline").unwrap();
    Git::new(&f.work).read(["add", "notes.txt"]).unwrap();
    Git::new(&f.work)
        .read([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "initial",
        ])
        .unwrap();
    f.insert(ID, Value::Null, vec![]);
    f.runtime
        .store()
        .unwrap()
        .update_agent_metadata(WORKSPACE, ID, |metadata| {
            metadata["git_worktree_enabled"] = json!(true);
            metadata["work_mode"] = json!("execute");
            metadata["permission_mode"] = json!("unrestricted");
        })
        .unwrap();
    let binding = f
        .runtime
        .change_worktree(
            WORKSPACE,
            ID,
            Some(Target::Create {
                branch_name: "tracked-edits".into(),
                start_ref: "HEAD".into(),
                include_uncommitted: false,
            }),
        )
        .unwrap();
    let worktree = PathBuf::from(binding["state"]["directory"].as_str().unwrap());
    request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
    let task = f.admit(ID, "edit the worktree");
    f.write_as_main(&task, &worktree, "notes.txt", b"worktree version");
    f.runtime
        .store()
        .unwrap()
        .finish(&task, Ok(vec![]))
        .unwrap();
    f.runtime.change_worktree(WORKSPACE, ID, None).unwrap();
    fs::write(f.work.join("notes.txt"), b"main version").unwrap();

    let checkpoint = request(&f, "GET", ID, "/checkpoints/1", Value::Null, StatusCode::OK).await;
    assert_eq!(checkpoint["data"]["execution_root"], json!(worktree));
    let restored = request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1,"actor_id":"main",
        "tracking_mode":"workspace_and_conversation"}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(restored["data"]["files"][0]["root"], json!(worktree));
    assert_eq!(fs::read(worktree.join("notes.txt")).unwrap(), b"baseline");
    assert_eq!(fs::read(f.work.join("notes.txt")).unwrap(), b"main version");
    assert_eq!(f.document(ID)["metadata"]["git_worktree"]["active"], false);
}

#[tokio::test]
async fn cross_actor_restore_keeps_the_other_actors_edit_to_the_same_file() {
    const BASE: &[u8] = b"main original\nseparator\nchild original\n";
    const MAIN: &[u8] = b"main edit\nseparator\nchild original\n";
    const CHILD: &[u8] = b"main original\nseparator\nchild edit\n";
    const BOTH: &[u8] = b"main edit\nseparator\nchild edit\n";

    for restore_main in [true, false] {
        let mut f = Fixture::new();
        f.insert(ID, Value::Null, vec![]);
        request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
        let root = f.work.join("child-working");
        fs::create_dir(&root).unwrap();
        let file = root.join("shared.txt");
        fs::write(&file, BASE).unwrap();
        let workspace = f.work.clone();
        let child = f.prepare_child_edit(&workspace, Value::Null).await;
        assert_eq!(child.root, root);
        let task = f.admit(ID, "Edit one region as main");
        let (body, remaining) = if restore_main {
            f.write_as_main(&task, &f.work, "child-working/shared.txt", MAIN);
            child.write(&[("shared.txt", BOTH)]);
            (
                json!({"seq":1,"actor_id":"main","tracking_mode":"workspace_and_conversation"}),
                CHILD,
            )
        } else {
            child.write(&[("shared.txt", CHILD)]);
            f.write_as_main(&task, &f.work, "child-working/shared.txt", BOTH);
            (child.restore_request(), MAIN)
        };
        f.finish_main(&task);
        assert_eq!(fs::read(&file).unwrap(), BOTH);

        let restored = request(&f, "POST", ID, "/restore", body.clone(), StatusCode::OK).await;
        assert_eq!(restored["data"]["actor_id"], body["actor_id"]);
        assert_eq!(restored["data"]["files"].as_array().unwrap().len(), 1);
        assert_eq!(restored["data"]["files"][0]["status"], "restored");
        assert_eq!(fs::read(&file).unwrap(), remaining);
    }
}

#[tokio::test]
async fn cross_actor_restore_leaves_the_entire_batch_unchanged_on_overlap() {
    let mut f = Fixture::new();
    f.insert(ID, Value::Null, vec![]);
    request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
    let workspace = f.work.clone();
    let child = f.prepare_child_edit(&workspace, Value::Null).await;
    let shared = child.root.join("z-shared.txt");
    let safe = child.root.join("a-safe.txt");
    fs::write(&shared, b"original shared\n").unwrap();
    fs::write(&safe, b"original safe\n").unwrap();
    child.write(&[("z-shared.txt", b"child shared\n"), ("a-safe.txt", b"child safe\n")]);
    let task = f.admit(ID, "Overlap the child edit as main");
    f.write_as_main(&task, &f.work, "child-working/z-shared.txt", b"main shared\n");
    f.finish_main(&task);
    let before = f.document(ID);
    let manifest = f.record_dir().join("actors").join(&child.actor).join("edits.json");
    let before_manifest = fs::read(&manifest).unwrap();
    let before_safe_modified = fs::metadata(&safe).unwrap().modified().unwrap();
    let checkpoint = format!("/checkpoints/{}?actor_id={}", child.seq, child.actor);
    let before_checkpoint = request(&f, "GET", ID, &checkpoint, Value::Null, StatusCode::OK).await;

    let failed = request(
        &f,
        "POST",
        ID,
        "/restore",
        child.restore_request(),
        StatusCode::CONFLICT,
    )
    .await;
    let files = failed["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["path"], "a-safe.txt");
    assert_eq!(files[0]["status"], "pending");
    assert_eq!(files[1]["path"], "z-shared.txt");
    assert_eq!(files[1]["status"], "conflict");
    assert!(files[1]["reason"].as_str().unwrap().contains("后续修改"));
    assert!(f.work.join(failed["report_path"].as_str().unwrap()).is_file());
    assert_eq!(fs::read(&safe).unwrap(), b"child safe\n");
    assert_eq!(fs::metadata(&safe).unwrap().modified().unwrap(), before_safe_modified);
    assert_eq!(fs::read(&shared).unwrap(), b"main shared\n");
    assert_eq!(fs::read(&manifest).unwrap(), before_manifest);
    assert_eq!(f.document(ID), before);
    assert_eq!(
        request(&f, "GET", ID, &checkpoint, Value::Null, StatusCode::OK).await,
        before_checkpoint,
    );
}

#[tokio::test]
async fn child_worktree_restore_preserves_carried_changes_and_leaves_parent_untouched() {
    let mut f = Fixture::new();
    Git::new(&f.work).read(["init", "--template="]).unwrap();
    fs::write(f.work.join("value.txt"), b"10\n").unwrap();
    Git::new(&f.work).read(["add", "value.txt"]).unwrap();
    Git::new(&f.work).read([
        "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
        "-c", "commit.gpgsign=false", "commit", "-m", "initial",
    ])
    .unwrap();
    f.insert(ID, Value::Null, vec![]);
    f.runtime
        .store()
        .unwrap()
        .update_agent_metadata(WORKSPACE, ID, |metadata| {
            metadata["git_worktree_enabled"] = json!(true);
            metadata["work_mode"] = json!("execute");
            metadata["permission_mode"] = json!("unrestricted");
        })
        .unwrap();
    let parent = f.runtime.change_worktree(
        WORKSPACE,
        ID,
        Some(Target::Create {
            branch_name: "parent-before-child".into(),
            start_ref: "HEAD".into(),
            include_uncommitted: false,
        }),
    ).unwrap();
    let parent_root = PathBuf::from(parent["state"]["directory"].as_str().unwrap());
    let parent_file = parent_root.join("value.txt");
    fs::write(&parent_file, b"20\n").unwrap();
    request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
    let child = f.prepare_child_edit(
        &parent_root,
        json!({"action":"create","branch_name":"child-with-carried-value","start_ref":"HEAD","include_uncommitted":true}),
    ).await;
    assert_ne!(child.root, parent_root);
    let child_file = child.root.join("value.txt");
    assert_eq!(fs::read(&child_file).unwrap(), b"20\n");
    child.write(&[("value.txt", b"30\n")]);
    assert_eq!(fs::read(&child_file).unwrap(), b"30\n");
    assert_eq!(fs::read(&parent_file).unwrap(), b"20\n");
    let parent_modified = fs::metadata(&parent_file).unwrap().modified().unwrap();

    let restored = request(&f, "POST", ID, "/restore", child.restore_request(), StatusCode::OK).await;
    assert_eq!(restored["data"]["files"].as_array().unwrap().len(), 1);
    assert_eq!(restored["data"]["files"][0]["root"], json!(child.root));
    assert_eq!(restored["data"]["files"][0]["status"], "restored");
    assert_eq!(fs::read(child_file).unwrap(), b"20\n");
    assert_eq!(fs::read(&parent_file).unwrap(), b"20\n");
    assert_eq!(fs::metadata(parent_file).unwrap().modified().unwrap(), parent_modified);
    assert_eq!(fs::read(f.work.join("value.txt")).unwrap(), b"10\n");
}

#[tokio::test]
async fn a_failed_admission_checkpoint_blocks_main_file_capture() {
    let f = Fixture::new();
    f.insert(ID, Value::Null, vec![]);
    request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
    fs::create_dir(f.record_dir().join("snapshots/1.json")).unwrap();
    let task = f.admit(ID, "input remains durable");
    assert_eq!(
        f.document(ID)["messages"][0]["content"],
        "input remains durable"
    );
    assert!(ActorCapture::for_main(&f.runtime.store().unwrap(), &task).is_err());
    let events = f.runtime.poll_task(WORKSPACE, &task, 0).unwrap();
    assert!(events.to_string().contains("versioning_error"));
}

#[tokio::test]
async fn before_checkpoints_survive_compaction_and_forks_keep_revisions_after_source_deletion() {
    let f = Fixture::new();
    let prefix = json!({"role":"assistant","content":"stored fixture transcript ".repeat(16_384),
        "message_id":"retained-prefix","future_message_field":{"value":17}});
    f.insert(ID, Value::Null, vec![prefix.clone()]);
    {
        let store = f.runtime.store().unwrap();
        store
            .update_agent_metadata(WORKSPACE, ID, |metadata| {
                metadata["future_header_field"] = json!({"saved":true})
            })
            .unwrap();
    }
    request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
    for text in ["turn-one", "turn-two"] {
        let task = f.admit(ID, text);
        f.runtime
            .store()
            .unwrap()
            .finish(
                &task,
                Ok(vec![
                    json!({"role":"assistant","content":format!("reply for {text}")}),
                ]),
            )
            .unwrap();
    }
    for sequence in 0_u64..=2 {
        let state = fs::read(f.record_dir().join(format!("snapshots/{sequence}.json"))).unwrap();
        assert!(
            state.len() < 8_192,
            "checkpoint {sequence} copied transcript bytes"
        );
        let state: Value = serde_json::from_slice(&state).unwrap();
        assert!(state.get("messages").is_none());
        assert_eq!(
            state["rust_message_revision"]["count"],
            1 + sequence.saturating_sub(1) * 2
        );
    }
    let first = f.document(ID)["messages"].as_array().unwrap()[..3].to_vec();
    let mut rewritten = f.document(ID);
    rewritten["messages"] = json!([{"role":"system","content":"compacted replacement"}]);
    rewritten["metadata"]["future_header_field"] = json!({"saved":false});
    rewritten["metadata"]["created_during_compression"] = json!(true);
    f.runtime
        .store()
        .unwrap()
        .persist(
            WORKSPACE,
            LegacyDocument::from_value(rewritten).unwrap(),
            false,
        )
        .unwrap();

    let result = request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":2,"mode":"copy"}),
        StatusCode::OK,
    )
    .await;
    let fork = result["data"]["conversation_id"].as_str().unwrap();
    let copied = f.document(fork);
    assert_eq!(copied["messages"], json!(first));
    assert_eq!(copied["metadata"]["versioning"]["last_input_seq"], 1);
    request(
        &f,
        "GET",
        fork,
        "/checkpoints/2",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    assert!(
        !f.data
            .join("save")
            .join(fork)
            .join("snapshots/2.json")
            .exists()
    );
    assert_eq!(
        copied["metadata"]["future_header_field"],
        json!({"saved":true})
    );
    assert!(
        copied["metadata"]
            .get("created_during_compression")
            .is_none()
    );
    assert_eq!(
        f.document(ID)["messages"][0]["content"],
        "compacted replacement"
    );

    f.runtime
        .store()
        .unwrap()
        .delete_conversation(WORKSPACE, ID)
        .unwrap();
    fs::remove_dir_all(f.record_dir()).unwrap();
    request(
        &f,
        "POST",
        fork,
        "/restore",
        json!({"seq":1}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(f.document(fork)["messages"], json!([prefix]));
}

#[tokio::test]
async fn a_copied_branch_keeps_its_earlier_ledger_when_the_source_is_deleted() {
    let f = Fixture::new();
    f.insert(ID, Value::Null, vec![]);
    request(&f, "POST", ID, "", json!({"enabled":true}), StatusCode::OK).await;
    for (input, file) in [("first input", "first.txt"), ("second input", "second.txt")] {
        let task = f.admit(ID, input);
        f.write_as_main(&task, &f.work, file, input.as_bytes());
        f.runtime
            .store()
            .unwrap()
            .finish(&task, Ok(vec![]))
            .unwrap();
    }
    let source = f.document(ID);
    let listed = request(&f, "GET", ID, "/checkpoints", Value::Null, StatusCode::OK).await;
    let copied = request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":2,"mode":"copy",
        "actor_id":"main","tracking_mode":"workspace_and_conversation"}),
        StatusCode::OK,
    )
    .await;
    let fork = copied["data"]["conversation_id"].as_str().unwrap();
    assert_eq!(f.document(ID), source);
    assert_eq!(
        request(&f, "GET", ID, "/checkpoints", Value::Null, StatusCode::OK).await,
        listed
    );
    assert_eq!(fs::read(f.work.join("first.txt")).unwrap(), b"first input");
    assert!(!f.work.join("second.txt").exists());

    f.runtime
        .store()
        .unwrap()
        .delete_conversation(WORKSPACE, ID)
        .unwrap();
    fs::remove_dir_all(f.record_dir()).unwrap();
    request(
        &f,
        "POST",
        fork,
        "/restore",
        json!({"seq":1,"actor_id":"main",
        "tracking_mode":"workspace_and_conversation"}),
        StatusCode::OK,
    )
    .await;
    assert!(!f.work.join("first.txt").exists());
    assert_eq!(f.document(fork)["messages"], json!([]));
}

#[test]
fn interrupted_checkpoint_recovers_files_at_the_metadata_commit_boundary() {
    for committed in [false, true] {
        let f = Fixture::new();
        f.insert(
            ID,
            json!({"enabled":true,"last_input_seq":0}),
            vec![message("persistent transcript")],
        );
        fs::create_dir_all(f.record_dir()).unwrap();
        let record = open_data_directory(&f.record_dir()).unwrap();
        let records = open_data_directory(&f.data.join("save")).unwrap();
        let before = f.document(ID)["metadata"]["versioning"].clone();
        let after = json!({"enabled":true,"last_input_seq":1});
        let mut tx =
            Transaction::for_versioning(&record, &records, WORKSPACE, ID, &before, &after).unwrap();
        tx.put(&format!("{ID}/meta.json"), br#"{"new":true}"#.to_vec())
            .unwrap();
        tx.interrupt_after(1).unwrap();
        {
            let store = f.runtime.store().unwrap();
            if committed {
                store
                    .update_agent_metadata(WORKSPACE, ID, |metadata| {
                        metadata["versioning"] = after.clone()
                    })
                    .unwrap();
            }
            integration::recover_pending(&store, WORKSPACE, ID).unwrap();
            assert!(transaction::pending(&record).unwrap().is_none());
        }
        assert_eq!(f.record_dir().join("meta.json").is_file(), committed);
        let document = f.document(ID);
        assert_eq!(
            document["metadata"]["versioning"],
            if committed { after } else { before }
        );
        assert_eq!(
            document["messages"],
            json!([message("persistent transcript")])
        );
    }
}

#[tokio::test]
async fn shallow_legacy_restores_binary_creates_and_deletes_files_then_prunes() {
    let f = Fixture::new();
    f.legacy_shallow();
    f.insert(OTHER, Value::Null, vec![]);
    let task = f.hold(OTHER, "another active task", crate::runtime::now());
    request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1}),
        StatusCode::CONFLICT,
    )
    .await;
    f.runtime
        .store()
        .unwrap()
        .tasks
        .get_mut(&task)
        .unwrap()
        .status = Status::Stopped;
    let restored = request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":"1"}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(restored["data"]["restored_seq"], 1);
    assert_eq!(fs::read(f.work.join("result.bin")).unwrap(), [0, 255, 10]);
    assert!(!f.work.join("recreated.txt").exists());
    assert_eq!(
        fs::read(f.work.join("nested/removed.txt")).unwrap(),
        b"formerly removed"
    );
    assert_eq!(
        fs::read(f.work.join("untracked.txt")).unwrap(),
        b"untouched"
    );
    assert!(!f.record_dir().join("snapshots/2.json").exists());
    let raw = f.document(ID);
    assert_eq!(raw["title"], "At checkpoint");
    assert_eq!(raw["messages"], json!([message("before")]));
    assert_eq!(raw["metadata"]["versioning"]["last_input_seq"], 1);
    assert_eq!(
        raw["metadata"]["frozen_system_prompt"],
        "Original frozen prompt"
    );
    assert_eq!(raw["metadata"]["project_path"], json!(f.work));
    let state = fs::read_to_string(f.record_dir().join("shallow_backups/state.jsonl")).unwrap();
    assert!(state.contains("future_field"));
    assert!(!state.contains("\"after\""));
    request(
        &f,
        "GET",
        ID,
        "/checkpoints/2",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn deep_rows_are_hidden_and_shallow_snapshot_anchors_still_allow_restore() {
    let f = Fixture::new();
    f.legacy_shallow();
    f.write_rows(&[
        json!({"seq":1,"message_index":0,"snapshot_file":"snapshots/1.json",
            "tracking_mode":"workspace_and_conversation"}),
        json!({"seq":2,"message_index":1,"snapshot_file":"snapshots/2.json",
            "tracking_mode":"conversation_only"}),
        json!({"seq":3,"message_index":1,"tracking_mode":"workspace_and_conversation"}),
    ]);
    let status = request(&f, "GET", ID, "", Value::Null, StatusCode::OK).await;
    assert_eq!(status["data"]["latest_seq"], 2);
    let listed = request(&f, "GET", ID, "/checkpoints", Value::Null, StatusCode::OK).await;
    let sequences: Vec<_> = listed["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["seq"].clone())
        .collect();
    assert_eq!(sequences, vec![json!(2), json!(1)]);
    request(
        &f,
        "GET",
        ID,
        "/checkpoints/3",
        Value::Null,
        StatusCode::NOT_FOUND,
    )
    .await;
    for scope in ["conversation_only", "workspace_and_conversation"] {
        request(
            &f,
            "POST",
            ID,
            "/restore",
            json!({"seq":3,"tracking_mode":scope}),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    request(&f, "POST", ID, "/restore", json!({"seq":1}), StatusCode::OK).await;
    assert_eq!(fs::read(f.work.join("result.bin")).unwrap(), [0, 255, 10]);
}

#[tokio::test]
async fn explicit_conversation_only_copies_legacy_history_without_workspace_writes() {
    let f = Fixture::new();
    f.legacy_shallow();
    let source = f.document(ID);
    let copied = request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1,"mode":"copy",
        "actor_id":"main","tracking_mode":"conversation_only"}),
        StatusCode::OK,
    )
    .await;
    let target = copied["data"]["conversation_id"].as_str().unwrap();
    assert_eq!(copied["data"]["files"], json!([]));
    assert!(copied["data"]["report_path"].is_null());
    assert_eq!(f.document(ID), source);
    assert_eq!(f.document(target)["messages"], json!([message("before")]));
    assert_eq!(
        fs::read(f.work.join("result.bin")).unwrap(),
        b"latest bytes"
    );
    assert_eq!(
        fs::read(f.work.join("recreated.txt")).unwrap(),
        b"created later"
    );
    assert!(!f.work.join("nested").exists());
    assert!(!f.work.join(".astrion").exists());

    fs::remove_dir_all(f.record_dir()).unwrap();
    request(
        &f,
        "POST",
        target,
        "/restore",
        json!({"seq":1}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(fs::read(f.work.join("result.bin")).unwrap(), [0, 255, 10]);
    assert_eq!(
        fs::read(f.work.join("nested/removed.txt")).unwrap(),
        b"formerly removed"
    );
    assert!(!f.work.join("recreated.txt").exists());
}

#[tokio::test]
async fn a_legacy_after_checkpoint_rewinds_only_subsequent_ledger_anchors() {
    for overlap in [false, true] {
        let f = Fixture::new();
        f.legacy_shallow();
        let task = f.admit(ID, "new ledger edit");
        let path = if overlap { "result.bin" } else { "native.txt" };
        f.write_as_main(&task, &f.work, path, b"new ledger bytes");
        f.runtime
            .store()
            .unwrap()
            .finish(&task, Ok(vec![]))
            .unwrap();
        let before = f.document(ID);
        let restored = request(
            &f,
            "POST",
            ID,
            "/restore",
            json!({"seq":1}),
            if overlap {
                StatusCode::CONFLICT
            } else {
                StatusCode::OK
            },
        )
        .await;
        if overlap {
            assert_eq!(f.document(ID), before);
            assert_eq!(fs::read(f.work.join(path)).unwrap(), b"new ledger bytes");
            assert!(
                restored["files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|file| { file["path"] == path && file["status"] == "conflict" })
            );
        } else {
            assert_eq!(f.document(ID)["messages"], json!([message("before")]));
            assert_eq!(fs::read(f.work.join("result.bin")).unwrap(), [0, 255, 10]);
            assert!(!f.work.join(path).exists());
        }
    }
}

#[tokio::test]
async fn conversation_only_can_copy_using_legacy_message_index() {
    let f = Fixture::new();
    f.insert(
        ID,
        json!({"enabled":true,"backup_mode":"full","tracking_mode":"conversation_only"}),
        vec![message("one"), message("two"), message("three")],
    );
    f.write_rows(&[json!({"seq":3,"message_index":0,"tree_hash":"older-tree","tracking_mode":"conversation_only"}),
        json!({"seq":4,"message_index":2,"tracking_mode":"conversation_only"})]);
    fs::write(f.work.join("untouched.txt"), b"latest").unwrap();
    let before = f.document(ID);
    let rows_before = fs::read(f.record_dir().join(INPUTS)).unwrap();
    let copied = request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":3,"mode":"copy"}),
        StatusCode::OK,
    )
    .await;
    let id = copied["data"]["conversation_id"].as_str().unwrap();
    assert_ne!(id, ID);
    assert_eq!(f.document(id)["messages"], json!([message("one")]));
    assert!(
        f.document(id)["metadata"]["versioning"]
            .get("backup_mode")
            .is_none()
    );
    assert_eq!(f.document(ID), before);
    assert_eq!(fs::read(f.record_dir().join(INPUTS)).unwrap(), rows_before);
    assert_eq!(fs::read(f.work.join("untouched.txt")).unwrap(), b"latest");
}

#[tokio::test]
async fn real_persist_error_rolls_back_workspace_and_record_bytes() {
    let f = Fixture::new();
    f.legacy_shallow();
    let before = f.document(ID);
    let inputs = f.record_dir().join(INPUTS);
    let rows_before = fs::read(&inputs).unwrap();
    let sql = rusqlite::Connection::open(
        f.conversation_file()
            .with_file_name(crate::conversation_db::FILENAME),
    )
    .unwrap();
    sql.execute_batch("CREATE TRIGGER fail_update BEFORE UPDATE ON conversations BEGIN SELECT RAISE(ABORT, 'test write failure'); END").unwrap();
    request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1}),
        StatusCode::SERVICE_UNAVAILABLE,
    )
    .await;
    assert_eq!(f.document(ID), before);
    assert_eq!(fs::read(&inputs).unwrap(), rows_before);
    assert_eq!(
        fs::read(f.work.join("result.bin")).unwrap(),
        b"latest bytes"
    );
    assert_eq!(
        fs::read(f.work.join("recreated.txt")).unwrap(),
        b"created later"
    );
    assert!(!f.work.join("nested").exists());
    assert!(f.record_dir().join("snapshots/2.json").exists());
    let records = open_data_directory(&f.data.join("save")).unwrap();
    assert!(
        transaction::pending_workspace(&records, WORKSPACE)
            .unwrap()
            .is_none()
    );
    sql.execute_batch("DROP TRIGGER fail_update").unwrap();
    request(&f, "POST", ID, "/restore", json!({"seq":1}), StatusCode::OK).await;
}

#[test]
fn interrupted_transaction_releases_other_conversation_only_after_recovery() {
    for committed in [false, true] {
        let f = Fixture::new();
        f.legacy_shallow();
        f.insert(OTHER, Value::Null, vec![]);
        let record = open_data_directory(&f.record_dir()).unwrap();
        let records = open_data_directory(&f.data.join("save")).unwrap();
        let before = f.document(ID);
        let mut raw = before.clone();
        raw["title"] = json!("committed");
        let next = LegacyDocument::from_value(raw).unwrap();
        let mut tx = Transaction::new(
            &record,
            &records,
            WORKSPACE,
            ID,
            Some(&f.work),
            Some(&before),
            &next,
        )
        .unwrap();
        let original_mode =
            transaction::capture(&open_data_directory(&f.work).unwrap(), "result.bin", true)
                .unwrap()
                .unwrap()
                .mode;
        tx.change(
            Scope::Workspace,
            "result.bin",
            Some(FileState::workspace(b"new".to_vec(), original_mode)),
        )
        .unwrap();
        tx.put(
            &format!("{ID}/meta.json"),
            br#"{"committed":true}"#.to_vec(),
        )
        .unwrap();
        tx.interrupt_after(1).unwrap();
        assert_eq!(fs::read(f.work.join("result.bin")).unwrap(), b"new");
        if committed {
            f.runtime
                .store()
                .unwrap()
                .persist(WORKSPACE, next, false)
                .unwrap();
        }
        let store = f.runtime.store().unwrap();
        verify_workspace_binding(&store, WORKSPACE, Some(&f.work)).unwrap();
        integration::recover_pending(&store, WORKSPACE, OTHER).unwrap();
        assert!(transaction::pending(&record).unwrap().is_none());
        assert!(
            transaction::pending_workspace(&records, WORKSPACE)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            fs::read(f.work.join("result.bin")).unwrap(),
            if committed {
                b"new".as_slice()
            } else {
                b"latest bytes".as_slice()
            }
        );
        assert_eq!(f.record_dir().join("meta.json").is_file(), committed);
        assert_eq!(
            store.read(WORKSPACE, ID).unwrap().raw()["title"],
            if committed { "committed" } else { "Now" }
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn shallow_rejects_escaped_destinations_and_corrupt_blobs_before_changes() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    f.legacy_shallow();
    let outside = f.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("removed.txt"), b"outside").unwrap();
    symlink(&outside, f.work.join("nested")).unwrap();
    let original = f.document(ID);
    request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1}),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await;
    assert_eq!(fs::read(outside.join("removed.txt")).unwrap(), b"outside");
    fs::remove_file(f.work.join("nested")).unwrap();
    fs::remove_file(f.record_dir().join("shallow_backups/1111111111111111@v1")).unwrap();
    request(
        &f,
        "POST",
        ID,
        "/restore",
        json!({"seq":1}),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await;
    assert_eq!(f.document(ID), original);
    assert_eq!(
        fs::read(f.work.join("result.bin")).unwrap(),
        b"latest bytes"
    );
    assert_eq!(
        fs::read(f.work.join("recreated.txt")).unwrap(),
        b"created later"
    );
}

#[cfg(unix)]
#[path = "../2026-12-14_持久终端回溯/terminal_restore.rs"]
mod terminal_restore;
