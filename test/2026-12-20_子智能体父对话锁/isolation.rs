use super::*;
use crate::sub_agents::{Create, ParentAccess, execution::Stop};
use std::sync::{Barrier, atomic::Ordering};

fn other(f: &Fixture) -> Parent {
    Parent {
        conversation_id: "conv_neighbor".into(),
        ..f.parent.clone()
    }
}

#[test]
fn restore_only_contends_with_the_same_database_and_parent() {
    let f = Fixture::new();
    let separate = Fixture::new();
    f.add(FIRST);
    f.consume(FIRST, &[("restore me", false)]);
    let reopened = f.app_after_restart();
    let seq = f.rows(FIRST)[0]["seq"].as_u64().unwrap();
    let plan = reopened
        .prepare_child_restore(&f.parent, FIRST, seq)
        .unwrap();
    let own = f.app.parent_state("fixture").unwrap();
    let same = own.lock().unwrap();
    let alias = Registry::new(f.data.join("."));
    assert!(
        alias
            .parent_lock("conv_fixture")
            .unwrap()
            .try_lock()
            .is_err()
    );
    let error = reopened
        .restore_child_context(&f.parent, &plan, "retry")
        .unwrap_err();
    assert!(error.contains("registry is busy"), "{error}");
    drop(same);
    let neighbor = f.app.parent_state(&other(&f).conversation_id).unwrap();
    let _neighbor = neighbor.lock().unwrap();
    let independent = separate.app.parent_state("conv_fixture").unwrap();
    let _independent = independent.lock().unwrap();
    reopened
        .restore_child_context(&f.parent, &plan, "retry")
        .unwrap();
    assert!(
        reopened
            .child_restore_applied(&f.parent, FIRST, "retry")
            .unwrap()
    );
}

#[test]
fn stale_parent_snapshot_cannot_overwrite_siblings_or_another_parent() {
    let f = Fixture::new();
    f.add(FIRST);
    f.add(SECOND);
    let db = &f.app.registry;
    let b = other(&f);
    let mut a_doc = db.parent_document(&f.parent.conversation_id).unwrap();
    let mut sibling = db.task_document(&f.parent.conversation_id, SECOND).unwrap();
    sibling["tasks"][SECOND]["summary"] = json!("newer");
    db.store(&sibling, Some(SECOND)).unwrap();
    let mut b_doc = db.parent_document(&b.conversation_id).unwrap();
    let id = "sub_neighbor";
    let row = &mut b_doc["tasks"][id];
    *row = json!({"task_id":id,"conversation_id":b.conversation_id,"agent_id":90,
        "pending_work":[{"message":"queued"}],"status":"running"});
    push_notice(&mut b_doc, &b, "keep this".into()).unwrap();
    db.store(&b_doc, Some(id)).unwrap();
    a_doc["tasks"][FIRST]["summary"] = json!("changed");
    db.store(&a_doc, Some(FIRST)).unwrap();
    let before = db.context(FIRST).unwrap();
    b_doc["tasks"][FIRST] = a_doc["tasks"][FIRST].clone();
    assert!(db.store(&b_doc, Some(id)).is_err());
    b_doc["tasks"][FIRST]["conversation_id"] = json!(b.conversation_id);
    let mut foreign = Context::new(&b_doc["tasks"][FIRST], "wrong owner");
    assert!(db.store_with_context(&b_doc, &mut foreign).is_err());
    assert_eq!(db.context(FIRST).unwrap(), before);
    a_doc["states"][&b.conversation_id] = json!({});
    assert!(db.store(&a_doc, None).is_err());
    let reopened = f.app_after_restart();
    let all = reopened.registry.document().unwrap();
    assert_eq!(all["tasks"][id], b_doc["tasks"][id]);
    assert_eq!(
        all["states"][&b.conversation_id],
        b_doc["states"][&b.conversation_id]
    );
    assert_eq!(all["tasks"][SECOND]["summary"], "newer");
    assert_eq!(all["tasks"][FIRST]["summary"], "changed");
    assert_eq!(db.reserve_agent_id().unwrap(), 91);
    b_doc["tasks"].as_object_mut().unwrap().shift_remove(FIRST);
    b_doc["tasks"]["sub_import"] =
        json!({"conversation_id":b.conversation_id,"task_id":"sub_import","agent_id":120});
    db.store(&b_doc, Some("sub_import")).unwrap();
    assert_eq!(reopened.registry.reserve_agent_id().unwrap(), 121);
}

fn create(f: &Fixture, parent: &Parent, name: &str) -> Result<Value, String> {
    let model = crate::runtime::ModelConfig::fixed(
        "http://127.0.0.1:1/chat/completions".into(),
        None,
        "fixture".into(),
    );
    f.app.create(parent, Create {
        model: &model, owner: "host", remote: None, execution_root: None, reasoning_effort: None,
        access: ParentAccess { limited: false, direct: false, unrestricted: true },
        metadata: &json!({}), authorize_worktree: &|_, _| unreachable!(),
        args: &json!({"name":name,"summary":"fixture","task":"test","intelligence":"same","access_level":"workspace_write"}),
    })
}

#[test]
fn concurrent_creation_serializes_names_and_capacity_but_not_other_parents() {
    let f = Fixture::new();
    f.app.execution.shutting_down.store(true, Ordering::Release);
    let b = other(&f);
    let race = |left: &Parent, right: &Parent, names: [&str; 2]| {
        let barrier = Barrier::new(2);
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                barrier.wait();
                create(&f, left, names[0])
            });
            barrier.wait();
            let second = create(&f, right, names[1]);
            [first.join().unwrap(), second]
        })
    };
    for result in race(&f.parent, &b, ["shared", "shared"]) {
        result.unwrap();
    }
    let results = race(&f.parent, &f.parent, ["Case", "case"]);
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(
        results
            .into_iter()
            .find_map(Result::err)
            .unwrap()
            .contains("已经使用")
    );
    fs::write(
        f.data.join("personalization.json"),
        r#"{"sub_agent_max_instances":3}"#,
    )
    .unwrap();
    let results = race(&f.parent, &f.parent, ["third", "fourth"]);
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(
        results
            .into_iter()
            .find_map(Result::err)
            .unwrap()
            .contains("上限")
    );
    let all = f.app.registry.document().unwrap();
    let tasks = all["tasks"].as_object().unwrap();
    assert_eq!(tasks.len(), 4);
    assert_eq!(
        tasks
            .values()
            .map(|r| r["agent_id"].as_u64().unwrap())
            .collect::<HashSet<_>>()
            .len(),
        4
    );
    let state = f.app.parent_state(&f.parent.conversation_id).unwrap();
    let held = state.lock().unwrap();
    let (sent, received) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let result = f
                .app
                .send(&b, &json!({"name":"shared","message":"follow up"}))
                .and_then(|_| f.app.stop_named(&b, &json!({"name":"shared"}), true));
            sent.send(result).unwrap();
        });
        let result = received.recv_timeout(std::time::Duration::from_secs(5));
        drop(held);
        result.unwrap().unwrap();
    });
    assert_eq!(
        f.app.status(&f.parent, &json!({})).unwrap()["results"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        f.app.status(&b, &json!({})).unwrap()["results"][0]["status"],
        "terminated"
    );
}

#[tokio::test]
async fn shutdown_reaches_all_parents_and_blocks_new_workers() {
    let f = Fixture::new();
    let b = other(&f);
    let mut receivers = Vec::new();
    for parent in [&f.parent, &b] {
        let (tx, rx) = tokio::sync::watch::channel(Stop::Continue);
        f.app
            .parent_state(&parent.conversation_id)
            .unwrap()
            .lock()
            .unwrap()
            .workers
            .insert(FIRST.into(), tx);
        receivers.push((parent, rx));
    }
    let drain = async {
        for (parent, mut rx) in receivers {
            rx.changed().await.unwrap();
            assert_eq!(*rx.borrow(), Stop::Shutdown);
            f.app.fail_worker(parent, FIRST);
        }
    };
    tokio::join!(f.app.shutdown_mcp(), drain);
    let late = Parent {
        conversation_id: "conv_late".into(),
        ..b
    };
    create(&f, &late, "late").unwrap();
    assert!(
        f.app
            .parent_state(&late.conversation_id)
            .unwrap()
            .lock()
            .unwrap()
            .workers
            .is_empty()
    );
}

#[tokio::test]
async fn questions_and_notice_acknowledgements_are_local_to_the_parent() {
    use crate::sub_agents::protocol::ASK_MASTER;
    let f = Fixture::new();
    f.app.execution.shutting_down.store(true, Ordering::Release);
    let b = other(&f);
    let mut pending = Vec::new();
    for (parent, name) in [(&f.parent, "left"), (&b, "right")] {
        create(&f, parent, name).unwrap();
        let doc = f
            .app
            .registry
            .parent_document(&parent.conversation_id)
            .unwrap();
        let id = doc["tasks"]
            .as_object()
            .unwrap()
            .keys()
            .next()
            .unwrap()
            .clone();
        let (tx, _rx) = tokio::sync::watch::channel(Stop::Continue);
        f.app
            .parent_state(&parent.conversation_id)
            .unwrap()
            .lock()
            .unwrap()
            .workers
            .insert(id.clone(), tx);
        let app = f.app.clone();
        let owner = parent.clone();
        let handle = tokio::spawn(async move {
            app.question(
                &owner,
                &id,
                ASK_MASTER,
                &json!({"question_id":"shared","question":name,"timeout_seconds":5}),
            )
            .await
        });
        pending.push((parent, name, handle));
    }
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while pending
            .iter()
            .any(|(parent, _, _)| f.app.pending_notices(parent).unwrap().is_empty())
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    for (parent, name, handle) in pending.into_iter().rev() {
        let notices = f.app.pending_notices(parent).unwrap();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].contains(name));
        let answer = json!({"question_id":"shared","answer":name});
        assert_eq!(
            f.app.answer(parent, None, &answer).unwrap()["success"],
            true
        );
        assert_eq!(handle.await.unwrap().unwrap()["answer"], name);
        assert_eq!(
            f.app.answer(parent, None, &answer).unwrap()["success"],
            false
        );
        f.app.ack_notices(parent, &notices).unwrap();
        assert!(f.app.ack_notices(parent, &notices).is_err());
        assert!(f.app.pending_notices(parent).unwrap().is_empty());
    }
}
