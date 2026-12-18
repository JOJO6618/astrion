use super::{
    CodexReply, Fixture, call, codex_models_body, codex_upstream, read_codex_cache,
    write_codex_credential,
};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

const ACCOUNT: &str = "openai-codex";
const OTHER: &str = "openai-codex-aaaaaaaa";

async fn restored_status(fixture: &Fixture, id: &str) -> Value {
    // Rebuild the router each time so no in-memory refresh result can help.
    let (status, body) = call(
        &fixture.app(),
        Method::GET,
        "/api/providers/catalog",
        None,
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = body["catalog"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["connection"] == true && row["id"] == id)
        .unwrap();
    row["models_sync_fallback"].clone()
}

#[tokio::test]
async fn failure_survives_reload_until_verified_refresh_or_logout() {
    let fixture = Fixture::new();
    for id in [ACCOUNT, OTHER] {
        write_codex_credential(&fixture, id, "access", "refresh", id);
    }
    let cache =
        json!({"models": codex_models_body()["models"], "etag": "tag", "client_version": "1.2.3"});
    fixture.write_json(&fixture.data.join("codex_models.json"), cache.clone());
    let bad = codex_upstream(vec![], vec![], (StatusCode::NOT_FOUND, json!({}))).await;
    let failed = fixture.app_with_codex(&bad.models_url, &bad.token_url, &bad.npm_url);
    let refresh = "/api/codex/models/refresh?account_id=openai-codex";
    let (_, body) = call(&failed, Method::POST, refresh, None, true).await;
    assert_eq!(body["fallback"], "cache");
    assert_eq!(read_codex_cache(&fixture, ACCOUNT), cache);
    assert_eq!(restored_status(&fixture, ACCOUNT).await, "cache");
    assert_eq!(restored_status(&fixture, OTHER).await, Value::Null);
    let path = fixture.data.join("codex_models.sync.json");
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved, json!({"fallback": "cache"}));

    let good = codex_upstream(
        vec![CodexReply {
            status: StatusCode::NOT_MODIFIED,
            body: Value::Null,
            etag: Some("tag".into()),
        }],
        vec![],
        (StatusCode::OK, json!({"version": "1.2.3"})),
    )
    .await;
    let recovered = fixture.app_with_codex(&good.models_url, &good.token_url, &good.npm_url);
    let (_, body) = call(&recovered, Method::POST, refresh, None, true).await;
    assert_eq!(body["not_modified"], true, "{body}");
    assert_eq!(restored_status(&fixture, ACCOUNT).await, Value::Null);
    assert!(!path.exists());

    let (_, body) = call(&failed, Method::POST, refresh, None, true).await;
    assert_eq!(body["fallback"], "cache");
    assert!(path.exists());
    let (_, body) = call(
        &failed,
        Method::POST,
        "/api/codex/logout?account_id=openai-codex",
        None,
        true,
    )
    .await;
    assert_eq!(body["success"], true, "{body}");
    assert!(!path.exists());
}
