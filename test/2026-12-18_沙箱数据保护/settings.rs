use super::*;
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn send(router: &Router, payload: Option<Value>) -> (StatusCode, Value) {
    let mut req = Request::builder().uri("/api/sandbox/data-access");
    let body = match payload {
        Some(v) => {
            req = req
                .method("POST")
                .header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(req.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn data_access_setting_round_trip_preserves_grants_until_restart() {
    let temp = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(uuid::Uuid::new_v4().to_string());
    let config = temp.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let file = config.join("host_sandbox_policy.json");
    let original =
        json!({"workspaces":{"example":{"writable":["/fixture"]}},"macos_writable_paths":[temp]});
    std::fs::write(&file, original.to_string()).unwrap();
    let start = || {
        let runtime = Runtime::open(temp.join("data")).unwrap();
        runtime.configure_host_processes(&config).unwrap();
        data_access_router(runtime)
    };
    let first = start();
    let state = |saved, effective| {
        (
            StatusCode::OK,
            json!({"success":true,"saved":saved,"effective":effective}),
        )
    };
    assert_eq!(send(&first, None).await, state(false, false));
    for invalid in [
        json!({"allowed":"true"}),
        json!({"allowed":true,"extra":true}),
        json!({}),
    ] {
        assert!(send(&first, Some(invalid)).await.0.is_client_error());
    }
    assert_eq!(read_object(&file).unwrap(), original);
    for next in [true, false, true] {
        assert_eq!(
            send(&first, Some(json!({"allowed":next}))).await,
            state(next, false)
        );
        assert_eq!(send(&first, None).await, state(next, false));
    }
    drop(first);
    let second = start();
    assert_eq!(send(&second, None).await, state(true, true));
    assert_eq!(
        send(&second, Some(json!({"allowed":false}))).await,
        state(false, true)
    );
    drop(second);
    assert_eq!(send(&start(), None).await, state(false, false));
    let mut stored = read_object(&file).unwrap();
    stored
        .as_object_mut()
        .unwrap()
        .remove(crate::process_runtime::data_guard::SETTING);
    assert_eq!(stored, original);
    std::fs::remove_dir_all(temp).unwrap();
}
