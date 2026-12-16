#[tokio::test]
async fn asta_manual_compression_coalesces_and_uses_the_existing_four_lanes() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    for busy in [false, true] {
        let (fixture, service, model, bodies, server) = fixture(false).await;
        super::super::state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":model.endpoint,"apikey":"synthetic"}]})).unwrap();
        service.state().unwrap().settings.model = "fixture".into();
        tokens(&service, 500);
        if busy {
            task(&service);
        }
        let id = service.state().unwrap().conversation_id.clone();
        assert!(service.request_manual_compression("wrong").is_err());
        for _ in 0..2 {
            let response = service
                .router()
                .oneshot(
                    Request::post("/api/asta/compress")
                        .header("content-type", "application/json")
                        .body(Body::from(json!({"conversation_id":id}).to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), 200);
        }
        assert!(service.manual_requested());
        service.compress_manual_idle().await.unwrap();
        if busy {
            assert!(bodies.lock().unwrap().is_empty());
            assert!(
                service
                    .compress_for_task("compression-fixture", &model, &[])
                    .await
                    .unwrap()
                    .is_some()
            );
        }
        assert!(!service.manual_requested());
        service.compress_manual_idle().await.unwrap();
        assert_eq!(bodies.lock().unwrap().len(), 4);
        assert_eq!(service.snapshot().unwrap()["compression_index"], 1);
        assert_eq!(service.context_tokens().unwrap(), 0);
        server.abort();
    }
}
