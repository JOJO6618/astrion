use super::*;
use std::fs;

#[test]
fn replay_reopens_without_reapplying_and_interrupted_outcomes_stay_unknown() {
    let temp = std::env::temp_dir().join(Uuid::new_v4().to_string());
    let data = temp.join("device");
    let project = temp.join("workspace");
    fs::create_dir_all(&project).unwrap();
    let store = DeviceStore::open(&data).unwrap();
    store
        .save_binding(
            "https://example.invalid",
            "target",
            "target",
            "runner",
            &crate::identity::new_key().unwrap(),
        )
        .unwrap();
    let share = store.add_share("project", &project).unwrap();
    let mut request = json!({"_peer":"controller-key", "_recipient":"target", "binding_id":Uuid::new_v4().to_string(),
        "activation":share.activation,"operation":"update_project_memory","arguments":{"name":"topic","content":"value"},
        "operation_id":"task/call", "environment":Environment::default()});
    let result = json!({"success":true,"marker":"first execution"});
    let version = json!({"topic":"first version"});
    let apply = |saved: Value| {
        assert!(saved.is_null());
        Ok((result.clone(), version.clone()))
    };
    assert_eq!(
        store
            .project_call(&share.id, &request, "topic", true, true, apply)
            .unwrap(),
        result
    );
    drop(store);
    let store = DeviceStore::open(&data).unwrap();
    let never =
        |_: Value| -> io::Result<(Value, Value)> { panic!("replayed or denied call executed") };
    assert_eq!(
        store
            .project_call(&share.id, &request, "topic", true, true, never)
            .unwrap(),
        result
    );
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut lookup = request.clone();
    lookup["operation"] = json!("project_receipt_status");
    lookup["digest"] = json!(URL_SAFE_NO_PAD.encode(project_call_hash(&request).unwrap()));
    lookup.as_object_mut().unwrap().remove("arguments");
    let probe = |req: &Value| store.project_call(&share.id, req, "", false, true, never);
    assert_eq!(probe(&lookup).unwrap(), json!({"status":"recorded","result":result}));
    let mut wrong_binding = lookup.clone();
    wrong_binding["binding_id"] = json!(Uuid::new_v4().to_string());
    assert_eq!(probe(&wrong_binding).unwrap(), json!({"status":"unconfirmed"}));
    lookup["digest"] = json!("mismatch");
    assert!(probe(&lookup).is_err());
    request["arguments"]["content"] = json!("different");
    assert!(
        store
            .project_call(&share.id, &request, "topic", true, true, never)
            .is_err()
    );
    request["operation_id"] = json!("task/interrupted");
    assert!(
        store
            .project_call(&share.id, &request, "topic", true, true, |saved| {
                assert_eq!(saved, version);
                Err(io::Error::other("receipt interrupted"))
            })
            .is_err()
    );
    assert_eq!(
        store
            .project_call(&share.id, &request, "topic", true, true, never)
            .unwrap()["error_code"],
        "remote_outcome_unknown"
    );
    request["binding_id"] = json!(Uuid::new_v4().to_string());
    store
        .project_call(&share.id, &request, "topic", false, true, |saved| {
            assert!(saved.is_null());
            Ok((json!({"success":true}), Value::Null))
        })
        .unwrap();
    assert!(store.unshare(&share.id).unwrap());
    assert!(
        store
            .project_call(&share.id, &request, "topic", true, true, never)
            .is_err()
    );
    drop(store);
    fs::remove_dir_all(temp).unwrap();
}
