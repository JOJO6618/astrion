use std::{fs, path::PathBuf};

use serde_json::{Value, json};
use uuid::Uuid;

use super::*;
use crate::sub_agents::execution::{consume_work, queue};
use crate::{conversation_db::Database, runtime::Runtime, tools::write_file::WRITE_NAME};

const FIRST: &str = "sub_first";
const SECOND: &str = "sub_second";

struct Fixture {
    root: PathBuf,
    data: PathBuf,
    parent: Parent,
    app: SubAgents,
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("astrion-child-history-{}", Uuid::new_v4()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let data = root.join("data");
        let workspace = root.join("workspace");
        fs::create_dir(&workspace).unwrap();
        let runtime = Runtime::open(&data).unwrap();
        runtime.bind_workspace("ws", &workspace).unwrap();
        let parent = Parent {
            workspace_id: "ws".into(),
            root: workspace,
            conversation_id: "conv_fixture".into(),
        };
        let db = data.join("conversations/ws");
        fs::create_dir_all(&db).unwrap();
        Database::open(&db)
            .unwrap()
            .save(
                &json!({"id":parent.conversation_id,"messages":[],"metadata":{}}),
                &json!({"id":parent.conversation_id}),
            )
            .unwrap();
        let app = SubAgents::new(&data, runtime);
        Self {
            root,
            data,
            parent,
            app,
        }
    }

    fn add(&self, actor: &str) {
        let mut doc = self.app.registry.parent_document(&self.parent.conversation_id).unwrap();
        let record = json!({"task_id":actor,"agent_id":1,"name":actor,"summary":"test",
            "conversation_id":self.parent.conversation_id,"workspace_root":self.parent.root,
            "working_dir":self.parent.root,"access_level":"workspace_write","status":"idle",
            "round_id":0,"pending_work":[]});
        let mut context = Context::new(&record, "fixed system");
        doc["tasks"][actor] = record;
        self.app
            .registry
            .store_with_context(&doc, &mut context)
            .unwrap();
    }

    fn consume(&self, actor: &str, messages: &[(&str, bool)]) -> Vec<String> {
        let mut doc = self.app.registry.parent_document(&self.parent.conversation_id).unwrap();
        let record = &mut doc["tasks"][actor];
        let mut ids = Vec::new();
        for (message, question) in messages {
            let work = queue(record, message, None).unwrap();
            if *question {
                work["rust_answer_question"] = json!({"id":"q","generation":"q1"});
            }
            ids.push(work["rust_work_id"].as_str().unwrap().to_owned());
        }
        let mut context = Context::load(&self.app.registry, actor).unwrap();
        let (_, checkpoints) = consume_work(record, &mut context, true).unwrap();
        record["status"] = json!("idle");
        context.set_status("idle", "completed");
        self.app
            .registry
            .store_consumed_work(&doc, &mut context, &self.parent, &checkpoints)
            .unwrap();
        ids
    }

    fn app_after_restart(&self) -> SubAgents {
        SubAgents::new(&self.data, self.app.runtime.clone())
    }

    fn rows(&self, actor: &str) -> Vec<Value> {
        self.app
            .list_child_checkpoints(&self.parent, actor)
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn contents(context: &Context) -> Vec<&str> {
    context
        .messages()
        .iter()
        .map(|message| message["content"].as_str().unwrap())
        .collect()
}

#[test]
fn child_history_batch_archives_each_parent_instruction_and_survives_rewrite_and_restart() {
    let f = Fixture::new();
    f.add(FIRST);
    f.add(SECOND);
    f.consume(SECOND, &[("stay in sibling", false)]);
    let mut context = Context::load(&f.app.registry, FIRST).unwrap();
    context.append_worktree(&f.parent.root, "test", 1, true);
    f.app.registry.save_context(&mut context).unwrap();
    let ids = f.consume(
        FIRST,
        &[
            ("first work", false),
            ("teammate question", true),
            ("second work", false),
        ],
    );
    let rows = f.rows(FIRST);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["actor_anchor"], ids[2]);
    assert_eq!(rows[0]["message_index"], 4);
    assert_eq!(rows[0]["message"], "second work");
    assert_eq!(rows[0]["boundary"], "before");
    assert_eq!(rows[1]["actor_anchor"], ids[0]);
    assert_eq!(rows[1]["message_index"], 2);

    let mut context = Context::load(&f.app.registry, FIRST).unwrap();
    assert_eq!(context.work_anchor(), Some(ids[2].as_str()));
    context.rewrite_history = true;
    context.document["messages"] = json!([{"role":"system","content":"compressed replacement"}]);
    context.document["stats"]["token_usage"]["total"] = json!(500);
    f.app.registry.save_context(&mut context).unwrap();
    let reopened = f.app_after_restart();
    let seq = rows[0]["seq"].as_u64().unwrap();
    let restore = reopened
        .prepare_child_restore(&f.parent, FIRST, seq)
        .unwrap();
    assert_eq!(restore.anchors, vec![ids[2].clone()]);
    assert!(
        !reopened
            .child_restore_applied(&f.parent, FIRST, "recovery_id")
            .unwrap()
    );
    reopened
        .restore_child_context(&f.parent, &restore, "recovery_id")
        .unwrap();
    reopened
        .restore_child_context(&f.parent, &restore, "recovery_id")
        .unwrap();
    drop(restore);
    let reopened = f.app_after_restart();
    assert!(
        reopened
            .child_restore_applied(&f.parent, FIRST, "recovery_id")
            .unwrap()
    );
    let restored = Context::load(&reopened.registry, FIRST).unwrap();
    let messages = contents(&restored);
    assert_eq!(messages[0], "fixed system");
    assert!(messages[1].contains("工作树环境变更"));
    assert_eq!(&messages[2..], ["first work", "teammate question"]);
    assert_eq!(restored.work_anchor(), Some(ids[0].as_str()));
    assert_eq!(restored.document["stats"]["token_usage"]["total"], 500);
    assert_eq!(f.rows(SECOND).len(), 1);
    assert_eq!(
        contents(&Context::load(&f.app.registry, SECOND).unwrap()),
        ["fixed system", "stay in sibling"]
    );

    let ids = f.consume(FIRST, &[("fresh direction", false)]);
    let rows = f.rows(FIRST);
    assert_eq!(rows[0]["actor_anchor"], ids[0]);
    assert!(rows[0]["seq"].as_u64().unwrap() > seq);
    let older = reopened
        .prepare_child_restore(&f.parent, FIRST, rows[1]["seq"].as_u64().unwrap())
        .unwrap();
    reopened
        .restore_child_context(&f.parent, &older, "earlier_id")
        .unwrap();
    let context = Context::load(&f.app.registry, FIRST).unwrap();
    assert_eq!(context.messages().len(), 2);
    assert_eq!(contents(&context)[0], "fixed system");
}

#[test]
fn child_history_parent_gate_restart_and_reports_preserve_actor_eligibility() {
    let f = Fixture::new();
    f.add(FIRST);
    f.add(SECOND);
    let anchor = f.consume(FIRST, &[("remove me", false)]).remove(0);
    let seq = f.rows(FIRST)[0]["seq"].as_u64().unwrap();
    let active = f.app.execution.actor_gate.work(&f.parent, SECOND).unwrap();
    assert!(!f.app.versioning_idle(&f.parent).unwrap());
    assert!(f.app.reserve_idle_versioning(&f.parent).is_err());
    drop(active);

    let mut doc = f.app.registry.parent_document(&f.parent.conversation_id).unwrap();
    let mut context = Context::load(&f.app.registry, FIRST).unwrap();
    let (event, output) = context.final_output("old report");
    let report_id = "msg_obsolete";
    remember_report(&mut doc["tasks"][FIRST], Some(&anchor), report_id);
    push_notice(
        &mut doc,
        &f.parent,
        notice(NoticeType::Output, FIRST, None, report_id, "old report"),
    )
    .unwrap();
    push_notice(
        &mut doc,
        &f.parent,
        notice(
            NoticeType::Output,
            SECOND,
            None,
            "msg_sibling",
            "sibling report",
        ),
    )
    .unwrap();
    doc["tasks"][FIRST]["status"] = json!("terminated");
    f.app
        .registry
        .store_checkpoint(&doc, &mut context, Some((&event, &output)))
        .unwrap();
    assert!(!f.app.versioning_idle(&f.parent).unwrap());
    assert!(f.app.reserve_idle_versioning(&f.parent).is_err());
    let cursor = f
        .app
        .registry
        .activity(FIRST, None, None, 20)
        .unwrap()
        .next_offset;

    let app = f.app_after_restart();
    let state = app.parent_state(&f.parent.conversation_id).unwrap();
    let guard = state.lock().unwrap();
    assert_eq!(app.list_actors(&f.parent).unwrap().len(), 2);
    assert!(!app.versioning_idle(&f.parent).unwrap());
    let gate = app.reserve_versioning_recovery(&f.parent).unwrap();
    let current = app.registry.document().unwrap();
    assert!(
        app.check_resumable(&guard, &f.parent, SECOND, &current["tasks"][SECOND])
            .is_err()
    );
    let plan = app.prepare_child_restore(&f.parent, FIRST, seq).unwrap();
    assert!(
        app.restore_child_context(&f.parent, &plan, "restore_id")
            .is_err()
    );
    assert!(
        !app.child_restore_applied(&f.parent, FIRST, "restore_id")
            .unwrap()
    );
    drop(guard);
    app.restore_child_context(&f.parent, &plan, "restore_id")
        .unwrap();
    drop(plan);
    drop(gate);

    let records = app.list_actors(&f.parent).unwrap();
    assert_eq!(records[0]["id"], FIRST);
    assert_eq!(records[0]["name"], FIRST);
    assert_eq!(records[0]["status"], "terminated");
    assert_eq!(
        Context::load(&app.registry, FIRST).unwrap().document["status"],
        "terminated"
    );
    let page = app
        .registry
        .activity(FIRST, Some(cursor), None, 20)
        .unwrap();
    assert!(page.reset);
    assert_eq!(page.entries[0]["subtype"], "history_restored");
    let notices = app.pending_notices(&f.parent).unwrap();
    assert_eq!(notices.len(), 2);
    assert!(notices[0].contains("sibling report"));
    assert!(notices[1].contains("先前汇报已撤回"));
    assert!(
        app.child_restore_applied(&f.parent, FIRST, "restore_id")
            .unwrap()
    );
    assert!(app.reserve_versioning_recovery(&f.parent).is_ok());
}

#[test]
fn child_history_restores_only_the_expected_registry_generation() {
    let f = Fixture::new();
    f.add(FIRST);
    f.consume(FIRST, &[("initial", false)]);
    let seq = f.rows(FIRST)[0]["seq"].as_u64().unwrap();
    let gate = f.app.reserve_idle_versioning(&f.parent).unwrap();
    let plan = f.app.prepare_child_restore(&f.parent, FIRST, seq).unwrap();
    let mut doc = f.app.registry.parent_document(&f.parent.conversation_id).unwrap();
    doc["tasks"][FIRST]["updated_at"] = json!(42);
    f.app.registry.store(&doc, Some(FIRST)).unwrap();
    assert!(
        f.app
            .restore_child_context(&f.parent, &plan, "stale")
            .unwrap_err()
            .contains("历史已变更")
    );
    assert!(
        !f.app
            .child_restore_applied(&f.parent, FIRST, "stale")
            .unwrap()
    );
    drop(plan);
    drop(gate);
    assert_eq!(f.rows(FIRST).len(), 1);
}

#[test]
fn child_history_native_write_archives_are_separate_with_versioning_disabled() {
    let f = Fixture::new();
    f.add(FIRST);
    f.add(SECOND);
    let a = f.consume(FIRST, &[("first write", false)]).remove(0);
    let b = f.consume(SECOND, &[("second write", false)]).remove(0);
    let doc = f.app.registry.document().unwrap();
    for (id, anchor, name) in [(FIRST, a, "one.txt"), (SECOND, b, "two.txt")] {
        let scope = ChildScope::bind(
            doc["tasks"][id].as_object().unwrap(),
            &f.parent.workspace_id,
            &f.parent.root,
            &f.data,
        )
        .unwrap();
        let write = scope
            .write(
                &f.app.runtime,
                &f.data,
                Some(&anchor),
                "tool_write",
                WRITE_NAME,
                json!({"file_path":name,"content":"new value\n"}),
                &[],
            )
            .unwrap();
        assert_eq!(write["success"], true, "{write}");
        let archive = f
            .parent
            .root
            .join(".astrion/modify_history/conv_fixture/children")
            .join(id)
            .join(format!("{anchor}.diff"));
        let contents = fs::read_to_string(archive).unwrap();
        assert!(contents.contains(&format!("diff --git a/{name} b/{name}")));
        assert!(contents.contains("+new value"));
    }
    assert!(!f.data.join("save/conv_fixture/actors").exists());
}

#[test]
fn child_history_native_backup_uses_the_authorized_destination_root() {
    let f = Fixture::new();
    f.add(FIRST);
    f.add(SECOND);
    let db = f.data.join("conversations/ws");
    Database::open(&db)
        .unwrap()
        .set_field(
            &f.parent.conversation_id,
            "metadata",
            "versioning",
            &json!({"enabled":true}),
        )
        .unwrap();
    let actual_root = f.parent.root.join("child-root");
    fs::create_dir(&actual_root).unwrap();
    let mut doc = f.app.registry.parent_document(&f.parent.conversation_id).unwrap();
    doc["tasks"][FIRST]["working_dir"] = json!(actual_root);
    doc["tasks"][FIRST]["execution_root"] = json!(actual_root);
    doc["tasks"][SECOND]["working_dir"] = json!(actual_root);
    doc["tasks"][SECOND]["execution_root"] = json!(actual_root);
    doc["tasks"][SECOND]["access_level"] = json!("working_dir_write");
    f.app.registry.store(&doc, Some(FIRST)).unwrap();
    f.app.registry.store(&doc, Some(SECOND)).unwrap();
    let first = f.consume(FIRST, &[("workspace writes", false)]).remove(0);
    let second = f.consume(SECOND, &[("narrow writes", false)]).remove(0);
    let scoped = |actor: &str| {
        ChildScope::bind(
            doc["tasks"][actor].as_object().unwrap(),
            &f.parent.workspace_id,
            &f.parent.root,
            &f.data,
        )
        .unwrap()
    };
    let outside = f.parent.root.join("outside.txt");
    let write_file = |scope: &ChildScope, anchor: &str, path: Value| {
        scope.write(
            &f.app.runtime,
            &f.data,
            Some(anchor),
            "write_id",
            WRITE_NAME,
            json!({"file_path":path,"content":"record me\n"}),
            &[],
        )
    };
    assert!(write_file(&scoped(SECOND), &second, json!(outside)).is_err());
    assert!(!outside.exists());
    let ledger = f.data.join("save/conv_fixture/actors");
    assert!(!ledger.join(SECOND).exists());
    for (path, disk) in [
        (json!("inside.txt"), actual_root.join("inside.txt")),
        (json!(outside), outside),
    ] {
        let result = write_file(&scoped(FIRST), &first, path).unwrap();
        assert_eq!(result["success"], true, "{result}");
        assert_eq!(fs::read_to_string(disk).unwrap(), "record me\n");
    }
    let changes: Value =
        serde_json::from_slice(&fs::read(ledger.join(FIRST).join("edits.json")).unwrap()).unwrap();
    assert_eq!(changes["edits"][0]["root"], json!(actual_root));
    assert_eq!(changes["edits"][0]["path"], "inside.txt");
    assert_eq!(changes["edits"][1]["root"], json!(f.parent.root));
    assert_eq!(changes["edits"][1]["path"], "outside.txt");
    assert_eq!(changes["pending"], json!({}));
}

#[path = "../2026-12-20_子智能体父对话锁/isolation.rs"]
mod isolation;
