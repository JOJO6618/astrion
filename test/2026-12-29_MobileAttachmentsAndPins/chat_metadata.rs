use super::*;

#[tokio::test]
async fn pinned_chat_metadata_only_returns_id_and_title() {
    let data = DataDir::new();
    data.write_fixture();
    let (model, _server) = MockModel::start(0, None);
    let app = mode(&data, model).router();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/chat/conversations/{CONVERSATION}/metadata"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        body_json(response).await["data"],
        json!({"id":CONVERSATION,"title":"Fixture Chat"})
    );
    let missing = app
        .oneshot(
            Request::builder()
                .uri("/api/chat/conversations/conv_missing/metadata")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}
