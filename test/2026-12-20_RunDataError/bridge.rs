use super::*;
use axum::{body::Body, http::Request};
use tower::ServiceExt;

#[tokio::test]
async fn dismiss_only_forwards_the_error_id_to_the_shell() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let shell = Router::new().route(
        "/rundata/dismiss-error",
        post(|Json(body): Json<Value>| async move {
            assert_eq!(body, json!({"error_id": "previous"}));
            Json(json!({"success": true, "dismissed": false}))
        }),
    );
    let task = tokio::spawn(async move { axum::serve(listener, shell).await.unwrap() });
    let mut bridge = DesktopBridge::from_env(PathBuf::new()).unwrap();
    Arc::get_mut(&mut bridge.0).unwrap().desktop = Some(Desktop {
        version: "test".into(),
        port: Some(port),
        build_id: String::new(),
        platform: String::new(),
        arch: String::new(),
        policy_protocol: false,
    });
    let call = |payload: Value| {
        bridge.router().oneshot(
            Request::post("/api/desktop/rundata/dismiss-error")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .unwrap(),
        )
    };
    for body in [json!({}), json!({"error_id": ""}), json!({"error_id": 1})] {
        assert_eq!(call(body).await.unwrap().status(), StatusCode::BAD_REQUEST);
    }
    let response = call(json!({"error_id": "previous", "data_root": "ignore"}))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"success": true, "dismissed": false})
    );
    task.abort();
}
