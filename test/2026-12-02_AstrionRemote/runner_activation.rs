use super::{DeviceStore, runner_read};
use serde_json::json;
use std::fs;
use uuid::Uuid;

#[test]
fn reopened_legacy_share_preserves_grant_identity_and_rejects_old_activation() {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let project = root.join("project");
    let data = root.join("device");
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("note.txt"), "runner marker").unwrap();
    drop(DeviceStore::open(&data).unwrap());
    let db = rusqlite::Connection::open(data.join("device.sqlite3")).unwrap();
    let legacy = Uuid::new_v4();
    db.execute_batch("DROP TABLE runner_share_ids").unwrap();
    db.execute(
        "INSERT INTO shares VALUES(?,?,?)",
        rusqlite::params![
            legacy.simple().to_string(),
            "project",
            project.canonicalize().unwrap().to_str().unwrap()
        ],
    )
    .unwrap();
    drop(db);
    let id = legacy.simple().to_string();
    let old = legacy.to_string();
    let info = json!({"operation":"workspace_info"});
    let read = |store: &DeviceStore, activation: &str| {
        runner_read(
            store,
            &data,
            &id,
            &json!({
                "operation":"read_file", "activation":activation,
                "arguments":{"path":"note.txt","type":"read"},
                "environment":{"execution_mode":"sandbox","network_access":"restricted"}
            }),
        )
    };
    let store = DeviceStore::open(&data).unwrap();
    assert_eq!(runner_read(&store, &data, &id, &info)["activation"], old);
    assert_eq!(read(&store, &old)["success"], true);
    assert!(store.unshare(&id).unwrap());
    assert!(!store.unshare(&id).unwrap());
    assert_eq!(read(&store, &old)["success"], false);
    drop(store);
    let store = DeviceStore::open(&data).unwrap();
    assert_eq!(store.add_share("new label", &project).unwrap().id, id);
    let new = runner_read(&store, &data, &id, &info)["activation"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(new, old);
    assert_eq!(read(&store, &old)["success"], false);
    assert!(
        read(&store, &new)["content"]
            .as_str()
            .unwrap()
            .contains("runner marker")
    );
    assert_eq!(store.add_share("renamed", &project).unwrap().id, id);
    assert_eq!(runner_read(&store, &data, &id, &info)["activation"], new);
    assert!(store.unshare(&id).unwrap());
    store.forget().unwrap();
    assert_ne!(store.add_share("fresh", &project).unwrap().id, id);
    drop(store);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bound_read_records_exact_bytes_only_for_the_authenticated_binding() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use ring::digest::{SHA256, digest};
    use rusqlite::Connection;
    let base = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let data = base.join("device");
    let root = base.join("project");
    fs::create_dir_all(&root).unwrap();
    let bytes = b"first\r\nsecond\r\n";
    fs::write(root.join("text.md"), bytes).unwrap();
    let store = DeviceStore::open(&data).unwrap();
    let db = Connection::open(data.join("device.sqlite3")).unwrap();
    db.execute(
        "INSERT INTO identity VALUES(1,'https://example.invalid','receiver','test','runner',X'00')",
        [],
    )
    .unwrap();
    let share = store.add_share("project", &root).unwrap();
    let binding = Uuid::new_v4().to_string();
    let activation = runner_read(&store, &data, &share.id, &json!({"operation":"workspace_info"}))["activation"].clone();
    let mut request = json!({"activation":activation,"binding_id":binding,"_peer":"sender","_recipient":"receiver",
        "operation":"read_file","arguments":{"path":"./text.md","type":"extract","segments":[{"start_line":1,"end_line":1}]},
        "environment":astrion_remote_device::session::Environment::default()});
    assert_eq!(
        runner_read(&store, &data, &share.id, &request)["success"],
        true
    );
    let (scope, key, value): (String, String, String) = db
        .query_row(
            "SELECT scope,topic,version FROM project_read_versions",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    let context: Vec<String> = serde_json::from_str(&scope).unwrap();
    assert_eq!(
        context,
        [
            "sender",
            "receiver",
            &share.id,
            &Uuid::parse_str(&share.activation).unwrap().to_string(),
            &binding
        ]
    );
    assert_eq!(key, "file\0text.md");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&value).unwrap()["sha256"],
        STANDARD.encode(digest(&SHA256, bytes))
    );
    let check = |req: &serde_json::Value, path: &str| {
        let mut probe = req.clone();
        probe["operation"] = json!("file_edit_precondition");
        probe["arguments"] = json!({"path":path});
        runner_read(&store, &data, &share.id, &probe)
    };
    assert_eq!(check(&request, "text.md")["expected"], serde_json::from_str::<serde_json::Value>(&value).unwrap());
    assert_eq!(check(&request, "new/file.md")["expected"], json!("missing"));
    assert!(!root.join("new").exists());
    assert_eq!(check(&request, ".git/config")["success"], false);
    fs::write(root.join("text.md"), b"first\nsecond\n").unwrap();
    assert_eq!(check(&request, "text.md")["error_code"], "remote_version_changed");
    assert_eq!(check(&request, "text.md")["error_code"], "remote_version_changed");
    request["binding_id"] = json!(Uuid::new_v4().to_string());
    assert_eq!(check(&request, "text.md")["error_code"], "read_before_edit_required");
    request["arguments"]["path"] = json!("missing.md");
    assert_eq!(
        runner_read(&store, &data, &share.id, &request)["success"],
        false
    );
    request["arguments"]["path"] = json!("text.md");
    request["_recipient"] = json!("other-receiver");
    assert_eq!(
        runner_read(&store, &data, &share.id, &request)["success"],
        false
    );
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM project_read_versions", [], |row| {
            row.get::<_, usize>(0)
        })
        .unwrap(),
        1
    );
    drop(db);
    drop(store);
    fs::remove_dir_all(base).unwrap();
}
