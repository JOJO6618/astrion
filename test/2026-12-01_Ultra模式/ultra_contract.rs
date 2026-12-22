//! Ultra 模式契约：真实输入切换、首轮冻结、压缩重建、引导逐项消费。
//!
//! 挂载点见 `backend-rust/src/runtime/ultra.rs` 末尾的 `#[path] mod contract`。
//! 断言一律读取完整对话文档（`Store::header` 不含 messages）。

use super::*;

use crate::runtime::store::{Task, TaskStart};
use std::{fs, path::PathBuf, sync::Arc};
use tokio::sync::oneshot;

const WORKSPACE: &str = "ws";

fn ultra_document(messages: Value, metadata: Value) -> Value {
    json!({"messages": messages, "metadata": metadata})
}

fn stored_user(text: &str) -> Value {
    json!({"message_id":"msg_user","role":"user","content":text,"metadata":{}})
}

fn switch(result: Option<Value>) -> Value {
    result.expect("expected a Swarm switch notice")
}

fn texts(document: &Value) -> Vec<String> {
    let rows = document["messages"].as_array().expect("messages");
    let initial = &rows[0];
    assert_eq!(initial["role"], "user");
    assert_eq!(initial["metadata"]["message_source"], "initial_context");
    assert_eq!(initial["metadata"]["visibility"], "hidden");
    assert!(initial["content"].as_str().unwrap().starts_with("<astrion_context>\n"));
    rows.iter().skip(1)
        .filter_map(|message| message["content"].as_str().map(str::to_owned))
        .collect()
}

// ---------------------------------------------------------------------------
// apply / selection
// ---------------------------------------------------------------------------

#[test]
fn apply_emits_one_hidden_user_message_per_switch() {
    let mut effective = false;
    assert_eq!(apply(&mut effective, false), None);

    let enabled = switch(apply(&mut effective, true));
    assert!(effective);
    assert_eq!(enabled["role"], "user");
    assert_eq!(enabled["content"], ENABLED.trim());
    assert_eq!(enabled["metadata"]["source"], "ultra_mode");
    assert_eq!(enabled["metadata"]["message_source"], "ultra_mode");
    assert_eq!(enabled["metadata"]["visibility"], "hidden");
    assert_eq!(enabled["metadata"]["starts_work"], false);
    assert!(ENABLED.starts_with("当前已启用 Swarm 协作模式。"));
    assert!(EXIT.starts_with("Swarm 模式已退出。"));

    let exit = switch(apply(&mut effective, false));
    assert!(!effective);
    assert_eq!(exit["content"], EXIT);
    assert_eq!(exit["metadata"]["visibility"], "hidden");
    // 状态未变时不重复通知。
    assert_eq!(apply(&mut effective, false), None);
}

#[test]
fn selection_requires_a_boolean_when_present() {
    assert_eq!(
        selection(&json!({"ultra_selected": true})).unwrap(),
        Some(true)
    );
    assert_eq!(
        selection(&json!({"ultra_selected": false})).unwrap(),
        Some(false)
    );
    assert_eq!(selection(&json!({})).unwrap(), None);
    for invalid in [
        json!({"ultra_selected": "true"}),
        json!({"ultra_selected": 1}),
        json!({"ultra_selected": null}),
    ] {
        let error = selection(&invalid).expect_err("non-boolean selection");
        assert_eq!(error.status, 400);
        assert!(error.message.contains("ultra_selected must be a boolean"));
    }
}

// ---------------------------------------------------------------------------
// admit：首轮静默冻结 / 后续每次切换返回通知
// ---------------------------------------------------------------------------

#[test]
fn first_turn_freezes_the_selection_without_a_notice() {
    for selected in [true, false] {
        let mut document = ultra_document(json!([]), json!({}));
        assert!(
            admit(&mut document, &json!({"ultra_selected": selected}))
                .unwrap()
                .is_none()
        );
        assert_eq!(document["metadata"]["ultra_selected"], selected);
        assert_eq!(document["metadata"]["ultra_effective"], selected);
    }
    let mut empty = ultra_document(json!([]), json!({"ultra_selected": false}));
    assert!(
        admit(&mut empty, &json!({"ultra_selected": true}))
            .unwrap()
            .is_none()
    );
    assert_eq!(empty["metadata"]["ultra_selected"], false);
    assert_eq!(empty["metadata"]["ultra_effective"], true);
}

#[test]
fn later_turns_notify_each_switch_and_validate_the_payload() {
    let mut document = ultra_document(
        json!([stored_user("earlier")]),
        json!({"ultra_selected": true, "ultra_effective": true}),
    );
    assert!(
        admit(&mut document, &json!({"ultra_selected": true}))
            .unwrap()
            .is_none()
    );

    let exit = switch(admit(&mut document, &json!({"ultra_selected": false})).unwrap());
    assert_eq!(exit["content"], EXIT);
    assert_eq!(document["metadata"]["ultra_effective"], false);

    // 已冻结但没有历史（压缩后重建前的中间态）同样属于后续轮次。
    let mut rebuilt = ultra_document(json!([]), json!({"frozen_system_prompt": "rules"}));
    let enabled = switch(admit(&mut rebuilt, &json!({"ultra_selected": true})).unwrap());
    assert_eq!(enabled["content"], ENABLED.trim());

    let mut invalid = ultra_document(json!([stored_user("earlier")]), json!({}));
    let error =
        admit(&mut invalid, &json!({"ultra_selected": "yes"})).expect_err("invalid selection");
    assert_eq!(error.status, 400);
    assert!(
        invalid["metadata"]["ultra_effective"].is_null(),
        "invalid payload must not write state"
    );
}

// ---------------------------------------------------------------------------
// 真实受理链路
// ---------------------------------------------------------------------------

struct Fixture {
    root: PathBuf,
    runtime: Runtime,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("astrion-swarm-mode-{}", uuid::Uuid::new_v4()));
        let project = root.join("project");
        fs::create_dir_all(&project).expect("project dir");
        let runtime = Runtime::open(root.join("data")).expect("runtime");
        runtime
            .bind_workspace(WORKSPACE, &project)
            .expect("bind workspace");
        Self { root, runtime }
    }

    fn document(&self, conversation: &str) -> Value {
        self.runtime
            .store()
            .expect("store")
            .read(WORKSPACE, conversation)
            .expect("conversation document")
            .into_raw()
    }

    fn update(&self, conversation: &str, update: impl FnOnce(&mut Value)) {
        self.runtime
            .store()
            .expect("store")
            .update_agent_metadata(WORKSPACE, conversation, update)
            .expect("metadata update");
    }

    fn admit(&self, payload: &Value) -> (String, String, Vec<Value>) {
        let model = crate::runtime::ModelConfig::fixed(
            "http://127.0.0.1:9/v1/chat/completions".into(),
            None,
            "fixture".into(),
        );
        let mut store = self.runtime.store().expect("store");
        let tools = store.workspace_tools[WORKSPACE].clone();
        let admitted = self
            .runtime
            .admit_task(
                &mut store,
                WORKSPACE,
                payload,
                &model,
                crate::runtime::TaskAdmission {
                    first_submission: None,
                    exclusive_workspace: false,
                    title: None,
                    metadata: None,
                    new_conversation_id: None,
                    user_message_metadata: None,
                    tools: Arc::new(tools),
                },
                None,
            )
            .expect("admission");
        (
            admitted.task_id,
            admitted.conversation_id,
            admitted.messages,
        )
    }

    /// 登记一个待消费引导的 Running 任务，或直接结束它。
    fn task(&self, conversation: &str, queued: usize, id: &str) -> Task {
        let (sender, _cancel) = oneshot::channel();
        let mut task = Task::new(
            TaskStart {
                id: id.into(),
                created_at: 1.0,
                message: "first turn".into(),
                model_key: None,
                message_source: None,
            },
            WORKSPACE,
            conversation.to_owned(),
            sender,
        );
        task.guidance_count = queued;
        task
    }

    fn finish(&self, task: &str) {
        self.runtime
            .store()
            .expect("store")
            .finish(task, Ok(Vec::new()))
            .expect("finish task");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// 一轮真实受理：首轮静默冻结，之后每次真实输入都追加一条隐藏通知。
#[tokio::test]
async fn real_submission_freezes_the_first_prompt_and_notifies_later_switches() {
    let fixture = Fixture::new();

    let (task, conversation, messages) =
        fixture.admit(&json!({"message": "first turn", "ultra_selected": true}));
    let document = fixture.document(&conversation);
    assert_eq!(document["metadata"]["ultra_selected"], true);
    assert_eq!(document["metadata"]["ultra_effective"], true);
    let frozen = document["metadata"]["frozen_system_prompt"]
        .as_str()
        .expect("frozen prompt")
        .to_owned();
    assert!(
        frozen.contains(ENABLED.trim()),
        "first prompt must carry the rule"
    );
    assert_eq!(
        texts(&document),
        vec!["first turn"],
        "first turn stores no notice"
    );
    // 首轮模型输入 = 冻结系统提示词 + 真实用户消息（不额外插通知）。
    let first_input = messages;
    assert_eq!(
        first_input.len(),
        3,
        "first input is frozen system + hidden context + user message"
    );
    assert_eq!(first_input[0]["role"], "system");
    assert!(
        first_input[0]["content"]
            .as_str()
            .expect("frozen system message")
            .contains(ENABLED.trim())
    );
    assert_eq!(first_input[1]["role"], "user");
    assert!(first_input[1]["content"].as_str().unwrap().starts_with("<astrion_context>\n"));
    assert_eq!(first_input[2]["content"], "first turn");
    assert!(
        !first_input
            .iter()
            .any(|message| message["metadata"]["source"] == "ultra_mode")
    );
    fixture.finish(&task);

    let (task, _, messages) = fixture.admit(&json!({
        "conversation_id": conversation,
        "message": "second turn",
        "ultra_selected": false,
    }));
    let document = fixture.document(&conversation);
    let exit = switch(Some(messages.last().cloned().expect("model input")));
    assert_eq!(exit["content"], crate::message_origin::event("ultra_mode", EXIT));
    assert_eq!(
        &messages[..first_input.len()],
        &first_input[..],
        "later input keeps the first-turn system + user prefix"
    );
    let stored = document["messages"].as_array().expect("messages");
    assert_eq!(stored.len(), 4);
    assert_eq!(stored[3]["content"], EXIT);
    assert_eq!(stored[3]["metadata"]["visibility"], "hidden");
    assert_eq!(stored[3]["metadata"]["source"], "ultra_mode");
    assert_eq!(document["metadata"]["ultra_effective"], false);
    assert_eq!(
        document["metadata"]["frozen_system_prompt"].as_str(),
        Some(frozen.as_str())
    );
    fixture.finish(&task);

    let (task, _, messages) = fixture.admit(&json!({
        "conversation_id": conversation,
        "message": "third turn",
        "ultra_selected": true,
    }));
    let document = fixture.document(&conversation);
    assert_eq!(messages.last().unwrap()["content"], crate::message_origin::event("ultra_mode", ENABLED.trim()));
    assert_eq!(
        &messages[..first_input.len()],
        &first_input[..],
        "the frozen prefix remains byte-identical on later turns"
    );
    assert_eq!(texts(&document)[3..], ["third turn", ENABLED.trim()]);
    assert_eq!(document["metadata"]["ultra_effective"], true);
    assert_eq!(
        document["metadata"]["frozen_system_prompt"].as_str(),
        Some(frozen.as_str())
    );
    fixture.finish(&task);
}

#[tokio::test]
async fn first_submission_without_ultra_freezes_a_regular_prompt() {
    let fixture = Fixture::new();
    let (task, conversation, _) = fixture.admit(&json!({"message": "plain turn"}));
    let document = fixture.document(&conversation);
    assert_eq!(document["metadata"]["ultra_effective"], false);
    assert!(
        !document["metadata"]["frozen_system_prompt"]
            .as_str()
            .expect("frozen prompt")
            .contains(ENABLED.trim())
    );
    assert_eq!(texts(&document), vec!["plain turn"]);
    fixture.finish(&task);
}

/// 模拟没有初始化记录的旧格式未冻结历史：重建使用旧 effective，再附上本次切换通知。
/// 当前手动压缩会原子重建冻结提示词和初始化记录，不会留下仅清空提示词的中间态。
#[tokio::test]
async fn manual_compression_rebuild_uses_the_previous_effective_state() {
    let fixture = Fixture::new();
    let (task, conversation, _) = fixture.admit(&json!({"message": "history"}));
    fixture.finish(&task);
    assert_eq!(
        fixture.document(&conversation)["metadata"]["ultra_effective"],
        false
    );

    {
        let store = fixture.runtime.store().expect("store");
        let path = store.conversation_path(WORKSPACE, &conversation).unwrap();
        let mut db = crate::conversation_db::Database::open(path.parent().unwrap()).unwrap();
        let mut legacy = db.read(&conversation).unwrap().unwrap();
        let summary = db.summary(&conversation).unwrap().unwrap();
        legacy["messages"].as_array_mut().unwrap().retain(|row| !crate::message_origin::is_initial(row));
        legacy["metadata"]["frozen_system_prompt"] = Value::Null;
        legacy["metadata"]["total_messages"] = json!(legacy["messages"].as_array().unwrap().len());
        db.save(&legacy, &summary).unwrap();
    }

    let (task, _, messages) = fixture.admit(&json!({
        "conversation_id": conversation,
        "message": "after compression",
        "ultra_selected": true,
    }));
    let document = fixture.document(&conversation);
    let rebuilt = document["metadata"]["frozen_system_prompt"]
        .as_str()
        .expect("compression must rebuild the prompt");
    assert!(
        !rebuilt.contains(ENABLED.trim()),
        "rebuild must use the pre-switch effective state"
    );
    assert_eq!(document["metadata"]["ultra_effective"], true);
    let notice = switch(Some(messages.last().cloned().expect("model input")));
    assert_eq!(notice["content"], crate::message_origin::event("ultra_mode", ENABLED.trim()));
    let rows = document["messages"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["content"], "history");
    assert!(crate::message_origin::is_initial(&rows[1]));
    assert!(rows[1]["content"].as_str().unwrap().starts_with("<astrion_context>\n"));
    assert_eq!(rows[2]["content"], "after compression");
    assert_eq!(rows[3]["content"], ENABLED.trim());
    assert_eq!(rows[3]["metadata"]["source"], "ultra_mode");
    assert_eq!(messages[1]["content"], rows[1]["content"]);
    fixture.finish(&task);
}

#[tokio::test]
async fn automatic_admissions_do_not_touch_ultra_state() {
    let fixture = Fixture::new();
    let (task, conversation, _) = fixture.admit(&json!({
        "message": "scheduled run",
        "message_source": "workflow",
        "ultra_selected": true,
    }));
    let document = fixture.document(&conversation);
    assert!(document["metadata"]["ultra_selected"].is_null());
    assert!(document["metadata"]["ultra_effective"].is_null());
    assert_eq!(texts(&document), vec!["scheduled run"]);
    fixture.finish(&task);
}

// ---------------------------------------------------------------------------
// 引导逐项消费
// ---------------------------------------------------------------------------

#[tokio::test]
async fn guidance_items_apply_the_selection_captured_when_queued() {
    let fixture = Fixture::new();
    let (task, conversation, _) = fixture.admit(&json!({"message": "first turn"}));
    fixture.finish(&task);
    let frozen = fixture.document(&conversation)["metadata"]["frozen_system_prompt"]
        .as_str()
        .expect("frozen prompt")
        .to_owned();

    let queue = json!({
        "pending": [],
        "paused": false,
        "guidance": [
            {"id": "g1", "source": "guidance", "created_at": 0, "text": "A 任务", "ultra_selected": true},
            {"id": "legacy", "source": "guidance", "created_at": 0, "text": "旧引导"},
            {"id": "g2", "source": "guidance", "created_at": 0, "text": "B 任务", "ultra_selected": false},
        ],
    });
    fixture.update(&conversation, |metadata| {
        metadata["runtime_message_queue"] = queue
    });

    let mut queued = fixture.task(&conversation, 3, "task_guidance");
    queued.guidance_inherited = 0;
    let consumed = {
        let store = fixture.runtime.store().expect("store");
        crate::runtime::guidance::consume(&store, &queued, &[], 2.0, false).expect("consume guidance")
    };
    let model = consumed.publish(&mut queued);
    assert_eq!(model[0]["content"], "A 任务");
    assert_eq!(model[1]["content"], format!("<astrion_notice source=\"ultra_mode\">\n{}\n</astrion_notice>", ENABLED.trim()));
    assert_eq!(model[2]["content"], "旧引导");
    assert_eq!(model[3]["content"], "B 任务");
    assert_eq!(model[4]["content"], format!("<astrion_notice source=\"ultra_mode\">\n{}\n</astrion_notice>", EXIT));

    let document = fixture.document(&conversation);
    assert_eq!(
        texts(&document),
        [
            "first turn",
            "A 任务",
            ENABLED.trim(),
            "旧引导",
            "B 任务",
            EXIT,
        ]
    );
    let messages = document["messages"].as_array().expect("messages");
    assert_eq!(messages[3]["metadata"]["source"], "ultra_mode");
    assert_eq!(messages[3]["metadata"]["visibility"], "hidden");
    assert_eq!(messages[6]["metadata"]["source"], "ultra_mode");
    assert_eq!(document["metadata"]["ultra_effective"], false);
    assert_eq!(
        document["metadata"]["runtime_message_queue"]["guidance"],
        json!([])
    );
    assert_eq!(
        document["metadata"]["frozen_system_prompt"].as_str(),
        Some(frozen.as_str())
    );
}

/// 已入队但任务在消费前停止：引导回到队列/草稿，不产生通知也不更新 effective。
#[tokio::test]
async fn stopped_task_recovers_the_queue_without_applying_ultra() {
    let fixture = Fixture::new();
    let (task, conversation, _) = fixture.admit(&json!({"message": "first turn"}));
    fixture.finish(&task);
    assert_eq!(
        fixture.document(&conversation)["metadata"]["ultra_effective"],
        false
    );

    let queue = json!({
        "pending": [],
        "paused": false,
        "guidance": [
            {"id": "g1", "source": "guidance", "created_at": 0, "text": "A 任务", "ultra_selected": true},
        ],
    });
    fixture.update(&conversation, |metadata| {
        metadata["runtime_message_queue"] = queue
    });

    {
        let mut store = fixture.runtime.store().expect("store");
        store.register_task(fixture.task(&conversation, 1, "task_stopped"));
        store
            .finish("task_stopped", Err("Task stopped".to_owned()))
            .expect("stop task");
    }

    let document = fixture.document(&conversation);
    assert_eq!(
        texts(&document),
        vec!["first turn"],
        "stopped task must not inject Swarm"
    );
    assert_eq!(document["metadata"]["ultra_effective"], false);
    let queue = &document["metadata"]["runtime_message_queue"];
    assert_eq!(queue["guidance"], json!([]));
    assert_eq!(queue["pending"][0]["text"], "A 任务");
    assert_eq!(queue["paused"], true);
}

#[tokio::test]
async fn running_menu_write_survives_an_older_submission_snapshot() {
    let fixture = Fixture::new();
    let (task, conversation, _) =
        fixture.admit(&json!({"message":"first", "reasoning_effort":"low"}));
    fixture
        .runtime
        .select_ultra(WORKSPACE, &conversation, true)
        .unwrap();
    let before = fixture.document(&conversation);
    assert_eq!(before["metadata"]["ultra_selected"], true);
    assert_eq!(before["metadata"]["ultra_effective"], false);
    fixture.finish(&task);
    let (next, _, _) = fixture.admit(&json!({"conversation_id":conversation,"message":"captured before menu write","ultra_selected":false}));
    let after = fixture.document(&conversation);
    assert_eq!(after["metadata"]["ultra_selected"], true);
    assert_eq!(after["metadata"]["ultra_effective"], false);
    assert_eq!(after["metadata"]["reasoning_effort"], "low");
    assert_eq!(
        after["metadata"]["frozen_system_prompt"],
        before["metadata"]["frozen_system_prompt"]
    );
    fixture.finish(&next);
}
