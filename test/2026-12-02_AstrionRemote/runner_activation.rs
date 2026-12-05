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
