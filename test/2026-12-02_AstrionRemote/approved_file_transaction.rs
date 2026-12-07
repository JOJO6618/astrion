use super::*;
use astrion_remote_device::{
    ExecutionPolicy,
    edit_authorization::VALID_SECONDS,
    link::RemoteWorkspace,
    session::{Binding, Environment},
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::signature::{Ed25519KeyPair, KeyPair};
use rusqlite::Connection;
use std::fs;

#[test]
fn target_file_transaction_rejects_stale_reads_and_replays_without_appending_twice() {
    let base = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let root = base.join("b");
    let controller_root = base.join("a");
    let data = base.join("data");
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    fs::create_dir_all(&controller_root).unwrap();
    let file = controller_root.join("notes.md");
    fs::write(&file, b"local bytes").unwrap();
    let store = DeviceStore::open(&data).unwrap();
    let controller = DeviceStore::open(&base.join("controller-data")).unwrap();
    let keys = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
    let peer = B64.encode(
        Ed25519KeyPair::from_pkcs8(keys.as_ref())
            .unwrap()
            .public_key(),
    );
    for (path, id) in [(&data, "B"), (&base.join("controller-data"), "A")] {
        Connection::open(path.join("device.sqlite3"))
            .unwrap()
            .execute(
                "INSERT INTO identity VALUES(1,'https://test.invalid',?1,?1,'test',?2)",
                rusqlite::params![id, keys.as_ref()],
            )
            .unwrap();
    }
    let id = controller.info().unwrap().unwrap();
    let share = store.add_share("project", &root).unwrap();
    let activation = Uuid::parse_str(&share.activation).unwrap();
    let binding = Binding {
        id: Uuid::new_v4().to_string(),
        source: "A".into(),
        relay: id.relay.clone(),
        controller: id.fingerprint.clone(),
        target: RemoteWorkspace {
            device: "B".into(),
            fingerprint: "test-target".into(),
            share: share.id.clone(),
            device_name: "runner".into(),
            name: "project".into(),
        },
        public_key: String::new(),
        activation: Some(activation.to_string()),
        grant_id: None,
        browser_available: false,
        process_available: false,
        worktree: None,
        policy: ExecutionPolicy::default(),
        environment: Environment::default(),
    };
    let signed = |call: &str, expected: FileVersion, args: Value| {
        let auth = EditAuthorization {
            target: "B".into(),
            share: Uuid::parse_str(&share.id).unwrap(),
            activation,
            binding: Uuid::parse_str(&binding.id).unwrap(),
            call: call.into(),
            environment: binding.environment.clone(),
            expected,
            worktree: None,
            tool: "write_file".into(),
            arguments_sha256: EditAuthorization::hash_arguments(&args).unwrap(),
            expires_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
                + VALID_SECONDS,
        };
        let sig = controller.sign_file_edit(&id, &auth).unwrap();
        json!({"operation":"write_file","arguments":args,"binding_id":binding.id,"_peer":peer,"_recipient":"B",
            "environment":binding.environment,"activation":activation,"operation_id":call,"authorization":auth,"signature":sig})
    };
    let run = |req: &Value| apply(&root, &data, &store, &share.id, true, req, &binding).unwrap();
    let first = signed(
        "task/one",
        FileVersion::Missing,
        json!({"file_path":"notes.md","content":"hello"}),
    );
    let first_result = run(&first);
    assert_eq!(first_result["success"], true);
    let version: FileVersion = serde_json::from_value(first_result["version"].clone()).unwrap();
    let append = signed(
        "task/two",
        version.clone(),
        json!({"file_path":"notes.md","append":true,"content":" world"}),
    );
    let done = run(&append);
    assert_eq!(done["success"], true);
    assert_eq!(run(&append), done);
    let source_dir = fs::read_dir(root.join(".astrion/modify_history"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let paths = fs::read_dir(&source_dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 1);
    let patch = fs::read(&paths[0]).unwrap();
    assert!(
        std::str::from_utf8(&patch)
            .unwrap()
            .contains("+hello world")
    );
    assert!(!std::str::from_utf8(&patch).unwrap().contains("-hello"));
    let archive = super::super::edit_archive::ArchiveKey::new(&binding, "task/two").unwrap();
    let local_root = controller_root.canonicalize().unwrap();
    assert!(
        archive
            .copy_verified(&local_root, &patch, "invalid")
            .is_err()
    );
    assert!(!local_root.join(".astrion").exists());
    archive
        .copy_verified(
            &local_root,
            &patch,
            done["edit_archive"]["sha256"].as_str().unwrap(),
        )
        .unwrap();
    assert_eq!(
        fs::read(local_root.join(paths[0].strip_prefix(&root).unwrap())).unwrap(),
        patch
    );

    assert_eq!(fs::read(root.join("notes.md")).unwrap(), b"hello world");
    let stale = signed(
        "task/three",
        version,
        json!({"file_path":"notes.md","content":"stale"}),
    );
    assert_eq!(run(&stale)["error_code"], "remote_version_changed");
    let mut changed = append.clone();
    changed["arguments"]["content"] = json!("forged");
    assert!(apply(&root, &data, &store, &share.id, true, &changed, &binding).is_err());
    let mut other_binding = binding.clone();
    other_binding.id = Uuid::new_v4().to_string();
    assert!(
        apply(
            &root,
            &data,
            &store,
            &share.id,
            true,
            &append,
            &other_binding
        )
        .is_err()
    );
    assert!(store.unshare(&share.id).unwrap());
    assert!(apply(&root, &data, &store, &share.id, true, &append, &binding).is_err());
    assert_eq!(fs::read(root.join("notes.md")).unwrap(), b"hello world");
    assert_eq!(fs::read(file).unwrap(), b"local bytes");
    drop(controller);
    drop(store);
    fs::remove_dir_all(base).unwrap();
}
