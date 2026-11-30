//! Regression tests for Codex model-catalog synchronization.
//!
//! These cover the 0.172.0 client-version floor: npm discovery failures never
//! touch the models endpoint when an account cache already exists, model
//! requests retry the same client version before giving up, and a first-time
//! sync falls back to the built-in floor instead of an older global setting.
//!
//! The fixture, loopback Codex upstream, and cache helpers are reused from the
//! parent `providers_contract` module.

use super::{
    CodexReply, Fixture, call, codex_models_body, codex_upstream, read_codex_cache,
    write_codex_credential,
};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

const ACCOUNT: &str = "openai-codex";
const SECONDARY: &str = "openai-codex-aaaaaaaa";

fn cached_models() -> Value {
    json!({
        "models": codex_models_body()["models"],
        "etag": "etag-cached-v1",
        "client_version": "1.2.3",
        "fetched_at": "2026-11-30T00:00:00.000000Z",
        "source": "online",
        "future_field": {"keep": [1, 2, null]}
    })
}

#[tokio::test]
async fn npm_failure_keeps_account_cache_and_skips_model_requests() {
    let fixture = Fixture::new();
    write_codex_credential(
        &fixture,
        ACCOUNT,
        "fixture-access",
        "fixture-refresh",
        "fixture-account",
    );
    let cached = cached_models();
    fixture.write_json(&fixture.data.join("codex_models.json"), cached.clone());
    let upstream = codex_upstream(
        vec![CodexReply {
            status: StatusCode::OK,
            body: codex_models_body(),
            etag: None,
        }],
        vec![],
        (StatusCode::NOT_FOUND, json!({"error": "missing"})),
    )
    .await;
    let app = fixture.app_with_codex(&upstream.models_url, &upstream.token_url, &upstream.npm_url);

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/codex/models/refresh?account_id={ACCOUNT}"),
        None,
        true,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["refreshed"], json!(false));
    assert_eq!(body["fallback"], json!("cache"));
    assert_eq!(body["error"], json!("http_404"));
    assert_eq!(body["models_count"], json!(2));
    assert!(
        upstream.model_requests.lock().unwrap().is_empty(),
        "a missing npm version must not trigger the models endpoint"
    );
    assert_eq!(
        read_codex_cache(&fixture, ACCOUNT),
        cached,
        "the failed sync must retain the account cache unchanged"
    );
}

#[tokio::test]
async fn model_requests_retry_the_same_version_until_success() {
    let fixture = Fixture::new();
    write_codex_credential(
        &fixture,
        ACCOUNT,
        "fixture-access",
        "fixture-refresh",
        "fixture-account",
    );
    let upstream = codex_upstream(
        vec![
            CodexReply {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                body: json!({"error": "boom"}),
                etag: None,
            },
            CodexReply {
                status: StatusCode::BAD_GATEWAY,
                body: json!({"error": "again"}),
                etag: None,
            },
            CodexReply {
                status: StatusCode::OK,
                body: codex_models_body(),
                etag: Some("etag-retried".into()),
            },
        ],
        vec![],
        (StatusCode::OK, json!({"version": "1.2.3"})),
    )
    .await;
    let app = fixture.app_with_codex(&upstream.models_url, &upstream.token_url, &upstream.npm_url);

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/codex/models/refresh?account_id={ACCOUNT}"),
        None,
        true,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["refreshed"], json!(true));
    assert_eq!(body["client_version"], json!("1.2.3"));
    assert_eq!(body["version_source"], json!("npm_latest"));
    assert_eq!(body["version_fallback"], json!(false));
    assert!(
        body.get("fallback").is_none(),
        "a retry that eventually succeeds is a normal success: {body}"
    );
    assert!(body.get("error").is_none(), "{body}");

    {
        let requests = upstream.model_requests.lock().unwrap();
        assert_eq!(requests.len(), 3, "two transient failures then success");
        for (_, query) in requests.iter() {
            assert_eq!(
                query.get("client_version").map(String::as_str),
                Some("1.2.3"),
                "retries must keep the discovered version"
            );
        }
    }

    let cache = read_codex_cache(&fixture, ACCOUNT);
    assert_eq!(cache["client_version"], json!("1.2.3"));
    assert_eq!(cache["etag"], json!("etag-retried"));
    assert_eq!(cache["models"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn model_requests_give_up_after_three_attempts_and_keep_cache() {
    let fixture = Fixture::new();
    write_codex_credential(
        &fixture,
        ACCOUNT,
        "fixture-access",
        "fixture-refresh",
        "fixture-account",
    );
    let cached = cached_models();
    fixture.write_json(&fixture.data.join("codex_models.json"), cached.clone());
    let upstream = codex_upstream(
        vec![CodexReply {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            body: json!({"error": "boom"}),
            etag: None,
        }],
        vec![],
        (StatusCode::OK, json!({"version": "1.2.3"})),
    )
    .await;
    let app = fixture.app_with_codex(&upstream.models_url, &upstream.token_url, &upstream.npm_url);

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/codex/models/refresh?account_id={ACCOUNT}"),
        None,
        true,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["refreshed"], json!(false));
    assert_eq!(body["fallback"], json!("cache"));
    assert_eq!(body["error"], json!("http_500"));
    assert_eq!(body["models_count"], json!(2));

    let requests = upstream.model_requests.lock().unwrap();
    assert_eq!(requests.len(), 3, "one version is retried at most three times");
    for (_, query) in requests.iter() {
        assert_eq!(
            query.get("client_version").map(String::as_str),
            Some("1.2.3"),
            "the retry loop must not rotate versions"
        );
    }
    drop(requests);

    assert_eq!(
        read_codex_cache(&fixture, ACCOUNT),
        cached,
        "exhausted retries must leave the old cache untouched"
    );
}

#[tokio::test]
async fn first_sync_bootstrap_uses_new_floor_over_old_global_version() {
    let fixture = Fixture::new();
    write_codex_credential(
        &fixture,
        ACCOUNT,
        "fixture-access",
        "fixture-refresh",
        "fixture-account",
    );
    // Older installs can persist the previous default in the global settings
    // file. There is no account model cache yet, so this value must not be sent
    // as-is; the built-in 0.172.0 floor is the lower bound.
    fixture.write_json(
        &fixture.data.join("codex_models.json"),
        json!({"client_version": "0.153.4"}),
    );
    let upstream = codex_upstream(
        vec![CodexReply {
            status: StatusCode::OK,
            body: codex_models_body(),
            etag: Some("etag-bootstrap".into()),
        }],
        vec![],
        (StatusCode::NOT_FOUND, json!({"error": "missing"})),
    )
    .await;
    let app = fixture.app_with_codex(&upstream.models_url, &upstream.token_url, &upstream.npm_url);

    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/api/codex/models/refresh?account_id={ACCOUNT}"),
        None,
        true,
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["success"], json!(true));
    assert_eq!(body["refreshed"], json!(true));
    assert_eq!(body["client_version"], json!("0.172.0"));
    assert_eq!(body["version_source"], json!("bootstrap"));
    assert_eq!(body["version_fallback"], json!(true));
    assert_eq!(body["fallback"], json!("bootstrap"));
    assert_eq!(body["error"], json!("http_404"));
    assert_eq!(body["models_count"], json!(2));

    let requests = upstream.model_requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        requests[0].1.get("client_version").map(String::as_str),
        Some("0.172.0"),
        "the old 0.153.4 global value must be raised to the new floor"
    );
    drop(requests);

    let cache = read_codex_cache(&fixture, ACCOUNT);
    assert_eq!(cache["client_version"], json!("0.172.0"));
    assert_eq!(cache["models"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn bootstrap_fallback_is_distinct_from_normal_success() {
    let fixture = Fixture::new();
    write_codex_credential(
        &fixture,
        ACCOUNT,
        "fixture-access",
        "fixture-refresh",
        "fixture-account",
    );
    write_codex_credential(
        &fixture,
        SECONDARY,
        "second-access",
        "second-refresh",
        "second-account",
    );
    let normal_upstream = codex_upstream(
        vec![CodexReply {
            status: StatusCode::OK,
            body: codex_models_body(),
            etag: Some("etag-normal".into()),
        }],
        vec![],
        (StatusCode::OK, json!({"version": "1.2.3"})),
    )
    .await;
    let app = fixture.app_with_codex(
        &normal_upstream.models_url,
        &normal_upstream.token_url,
        &normal_upstream.npm_url,
    );

    let (status, normal) = call(
        &app,
        Method::POST,
        &format!("/api/codex/models/refresh?account_id={ACCOUNT}"),
        None,
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{normal}");
    assert_eq!(normal["refreshed"], json!(true));
    assert_eq!(normal["version_source"], json!("npm_latest"));
    assert_eq!(normal["version_fallback"], json!(false));
    assert!(
        normal.get("fallback").is_none(),
        "a normal success must not advertise a fallback: {normal}"
    );
    assert!(normal.get("error").is_none(), "{normal}");

    let bootstrap_upstream = codex_upstream(
        vec![CodexReply {
            status: StatusCode::OK,
            body: codex_models_body(),
            etag: Some("etag-bootstrap".into()),
        }],
        vec![],
        (StatusCode::NOT_FOUND, json!({"error": "missing"})),
    )
    .await;
    let app = fixture.app_with_codex(
        &bootstrap_upstream.models_url,
        &bootstrap_upstream.token_url,
        &bootstrap_upstream.npm_url,
    );

    let (status, bootstrapped) = call(
        &app,
        Method::POST,
        &format!("/api/codex/models/refresh?account_id={SECONDARY}"),
        None,
        true,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{bootstrapped}");
    assert_eq!(bootstrapped["refreshed"], json!(true));
    assert_eq!(bootstrapped["version_source"], json!("bootstrap"));
    assert_eq!(bootstrapped["version_fallback"], json!(true));
    assert_eq!(bootstrapped["fallback"], json!("bootstrap"));
    assert_eq!(bootstrapped["error"], json!("http_404"));
}
