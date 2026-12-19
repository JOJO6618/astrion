use super::{Runtime, Timeline, tests::Fixture};
use serde_json::json;
use std::fs;

#[test]
fn idle_reads_keep_the_same_handle_and_directory_entries() {
    let fixture = Fixture::new();
    let root = fixture.data.join("asta");
    let timeline = Timeline::open(&root).unwrap();
    timeline.put("one", json!({"text":"hello"})).unwrap();
    // TEMP objects belong to the handle, not the database file.
    timeline
        .connect()
        .unwrap()
        .execute_batch("CREATE TEMP TABLE marker(id)")
        .unwrap();
    let directory_time = fs::metadata(&root).unwrap().modified().unwrap();
    for _ in 0..100 {
        assert!(timeline.get("one").unwrap().is_some());
        assert_eq!(timeline.revision().unwrap(), 1);
        assert!(
            timeline.changes(1).unwrap()["messages"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(root.join("messages.sqlite3-wal").is_file());
        assert!(root.join("messages.sqlite3-shm").is_file());
    }
    assert_eq!(
        directory_time,
        fs::metadata(&root).unwrap().modified().unwrap()
    );
    timeline
        .connect()
        .unwrap()
        .prepare("SELECT * FROM temp.marker")
        .unwrap();
    drop(timeline);
    assert!(!root.join("messages.sqlite3-wal").exists());
    assert!(!root.join("messages.sqlite3-shm").exists());
    assert!(Timeline::open(&root).unwrap().get("one").unwrap().is_some());
}

#[test]
fn skip_settled_files_and_repair_only_the_pending_user_message() {
    let fixture = Fixture::new();
    let service = fixture.service(Runtime::open(&fixture.data).unwrap());
    {
        let mut state = service.state().unwrap();
        state.settings.enabled = true;
        state.welcomed = true;
        state.consumed.insert("done".into());
        state.canceled.insert("cancel".into());
    }
    for id in ["done", "cancel"] {
        service
            .queue(&json!({"id":id,"source":null,"payload":{"message":"old"}}))
            .unwrap();
    }
    service.flush().unwrap();
    assert_eq!(service.0.timeline.revision().unwrap(), 0);
    // A settled file must not even be decoded during later polls.
    fs::write(service.inbox_path("done"), b"not JSON").unwrap();
    service.flush().unwrap();
    service
        .queue(&json!({"id":"pending","source":null,"created_at":1.0,
        "payload":{"message":"recover"}}))
        .unwrap();
    // The isolated catalog has no model. Repair happens before model selection.
    for _ in 0..2 {
        assert!(service.flush().is_err());
        assert_eq!(
            service.0.timeline.get("pending").unwrap().unwrap()["text"],
            "recover"
        );
        assert_eq!(service.0.timeline.revision().unwrap(), 1);
        assert!(!service.state().unwrap().consumed.contains("pending"));
    }
}

#[test]
fn a_busy_handle_does_not_block_another_reader_or_leak_an_open_transaction() {
    let fixture = Fixture::new();
    let timeline = Timeline::open(&fixture.data).unwrap();
    let db = timeline.connect().unwrap();
    db.execute_batch("BEGIN IMMEDIATE; UPDATE clock SET revision=9")
        .unwrap();
    assert_eq!(timeline.revision().unwrap(), 0);
    drop(db);
    timeline
        .put("stream", json!({"status":"streaming","task_id":"t"}))
        .unwrap();
    timeline.close_streams(Some("t")).unwrap();
    assert_eq!(
        timeline.get("stream").unwrap().unwrap()["status"],
        "interrupted"
    );
    assert_eq!(timeline.revision().unwrap(), 2);
    let db = timeline.connect().unwrap();
    db.execute_batch("BEGIN IMMEDIATE; UPDATE clock SET revision=10")
        .unwrap();
    drop(db);
    assert_eq!(timeline.revision().unwrap(), 2);
}

#[test]
fn idle_service_polling_keeps_timeline_files_stable() {
    let fixture = Fixture::new();
    let service = fixture.service(Runtime::open(&fixture.data).unwrap());
    {
        let mut state = service.state().unwrap();
        state.settings.enabled = true;
        state.settings.notifications = true;
        state.welcomed = true;
    }
    let poll = || {
        service.flush().unwrap();
        assert_eq!(service.snapshot().unwrap()["revision"], 0);
        assert_eq!(service.claim_notifications().unwrap()["data"], json!([]));
    };
    poll();
    let stamps = || {
        [
            "asta",
            "asta/messages.sqlite3-wal",
            "asta/messages.sqlite3-shm",
        ]
        .map(|name| {
            fs::metadata(fixture.data.join(name))
                .unwrap()
                .modified()
                .unwrap()
        })
    };
    let before = stamps();
    for _ in 0..100 {
        poll();
    }
    assert_eq!(before, stamps());
}
