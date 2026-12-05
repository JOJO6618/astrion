use super::*;
use serde_json::json;

#[test]
fn approval_is_specific_to_peer_publication_binding_content_call_and_version() {
    let directory = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let store = DeviceStore::open(&directory).unwrap();
    let key = crate::identity::new_key().unwrap();
    let peer = B64.encode(pair(&key).unwrap().public_key());
    store
        .save_binding("https://example.invalid", "a", "controller", "host", &key)
        .unwrap();
    let args = json!({"file_path":"notes.md","content":"hello"});
    let auth = EditAuthorization {
        target: "b".into(),
        share: Uuid::new_v4(),
        activation: Uuid::new_v4(),
        binding: Uuid::new_v4(),
        call: "task/call".into(),
        environment: Environment::default(),
        expected: FileVersion::Missing,
        worktree: None,
        tool: "write_file".into(),
        arguments_sha256: EditAuthorization::hash_arguments(&args).unwrap(),
        expires_at: 1050,
    };
    let identity = store.info().unwrap().unwrap();
    let signature = store.sign_file_edit(&identity, &auth).unwrap();
    let check = |a: &EditAuthorization, body: &Value| {
        a.verify(
            &peer,
            &identity.fingerprint,
            "b",
            auth.share,
            auth.activation,
            body,
            1000,
            &signature,
        )
    };
    check(&auth, &args).unwrap();
    assert!(check(&auth, &json!({"file_path":"other.md","content":"hello"})).is_err());
    assert!(check(&auth, &json!({"file_path":"notes.md","content":"changed"})).is_err());
    for changed in [
        EditAuthorization {
            binding: Uuid::new_v4(),
            ..auth.clone()
        },
        EditAuthorization {
            expected: FileVersion::Sha256("changed".into()),
            ..auth.clone()
        },
        EditAuthorization {
            call: "task/other".into(),
            ..auth.clone()
        },
        EditAuthorization {
            tool: "run_command".into(),
            ..auth.clone()
        },
        EditAuthorization {
            environment: Environment {
                execution_mode: "direct".into(),
                ..Environment::default()
            },
            ..auth.clone()
        },
    ] {
        assert!(check(&changed, &args).is_err());
    }
    assert!(
        auth.verify(
            &peer,
            &identity.fingerprint,
            "c",
            auth.share,
            auth.activation,
            &args,
            1000,
            &signature
        )
        .is_err()
    );
    assert!(
        auth.verify(
            &peer,
            &identity.fingerprint,
            "b",
            auth.share,
            Uuid::new_v4(),
            &args,
            1000,
            &signature
        )
        .is_err()
    );
    assert!(
        auth.verify(
            &peer,
            &identity.fingerprint,
            "b",
            auth.share,
            auth.activation,
            &args,
            1051,
            &signature
        )
        .is_err()
    );
    let other = crate::identity::new_key().unwrap();
    let other_peer = B64.encode(pair(&other).unwrap().public_key());
    assert!(
        auth.verify(
            &other_peer,
            &identity.fingerprint,
            "b",
            auth.share,
            auth.activation,
            &args,
            1000,
            &signature
        )
        .is_err()
    );
    drop(store);
    std::fs::remove_dir_all(directory).unwrap();
}
