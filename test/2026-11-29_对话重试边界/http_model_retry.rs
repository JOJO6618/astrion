//! Shared HTTP failure classification and model-request retry boundaries.
//!
//! These tests deliberately use a real local HTTP server and the production
//! `complete_with_usage` path. They pin:
//! - transient 429 without quota evidence is retryable;
//! - 429 with explicit subscription quota evidence is not retryable;
//! - `Retry-After` is carried into the model retry delay;
//! - malformed output containing the word `timeout` stays an invalid-output
//!   error instead of becoming a transport timeout.

use std::time::Duration;

use axum::{body::Body, http::StatusCode, response::Response};
use serde_json::json;

use crate::goals::GoalFailure;
use crate::model::retry::{Attempt, TurnRetries, MALFORMED_CALL};

use super::{complete_with_usage, Server, TEST_TIMEOUT};

fn http_failure_response(
    status: StatusCode,
    retry_after: Option<&str>,
    body: serde_json::Value,
) -> Response {
    let mut builder = Response::builder()
        .status(status)
        .header("content-type", "application/json");
    if let Some(value) = retry_after {
        builder = builder.header("retry-after", value);
    }
    builder.body(Body::from(body.to_string())).unwrap()
}

async fn request_error(endpoint: &str) -> String {
    tokio::time::timeout(
        TEST_TIMEOUT,
        complete_with_usage(endpoint, None, "fixture", &[], &[], |_| {}),
    )
    .await
    .unwrap()
    .unwrap_err()
}

#[tokio::test]
async fn transient_429_is_retryable_and_retry_after_drives_model_backoff() {
    let mut server = Server::start(vec![http_failure_response(
        StatusCode::TOO_MANY_REQUESTS,
        Some("7"),
        json!({"error":{"type":"rate_limit","message":"slow down"}}),
    )])
    .await;
    let error = request_error(&server.endpoint("/v1/chat/completions")).await;

    assert!(
        error.contains("HTTP 429 Too Many Requests [Retry-After=7]"),
        "{error}"
    );
    assert!(error.contains("rate_limit"), "{error}");
    assert!(error.contains("slow down"), "{error}");

    let failure = GoalFailure::from_message(&error);
    assert_eq!(failure.status_code, Some(429));
    assert_eq!(failure.reason(), "retryable");
    assert_eq!(failure.retry_after, Some(7.0));
    assert_eq!(Attempt::delay_for(&error), Duration::from_secs(7));

    let mut retries = TurnRetries::default();
    let retry = retries
        .next(&Attempt::new(1, true), &error)
        .expect("transient 429 must enter the model retry budget");
    assert_eq!(retry.delay, Duration::from_secs(7));
    assert_eq!(retry.start_event()["max_attempts"], 10);
    assert!(server.received().await.body["model"] == "fixture");
}

#[tokio::test]
async fn explicit_subscription_quota_429_is_not_retryable() {
    let mut server = Server::start(vec![http_failure_response(
        StatusCode::TOO_MANY_REQUESTS,
        None,
        json!({"error":{
            "type":"usage_limit_reached",
            "message":"The usage limit has been reached"
        }}),
    )])
    .await;
    let error = request_error(&server.endpoint("/v1/chat/completions")).await;

    assert!(error.contains("HTTP 429 Too Many Requests"), "{error}");
    assert!(error.contains("usage_limit_reached"), "{error}");

    let failure = GoalFailure::from_message(&error);
    assert_eq!(failure.status_code, Some(429));
    assert_eq!(failure.reason(), "quota_exhausted");
    assert!(!Attempt::new(1, true).should_retry(&error));
    assert!(
        TurnRetries::default()
            .next(&Attempt::new(1, true), &error)
            .is_none(),
        "quota exhaustion must not consume model retry attempts"
    );
    assert!(server.received().await.body["model"] == "fixture");
}

#[test]
fn malformed_output_containing_timeout_is_an_invalid_output_not_a_transport_timeout() {
    let error =
        format!("{MALFORMED_CALL}Chat Completions tool call 0 has invalid JSON arguments: timeout");

    // This is a provider protocol/output error, not a transport timeout. The
    // shared classifier must not turn the bare word into a transport retry.
    assert!(crate::model::retry::invalid_output(&error));
    let failure = GoalFailure::from_message(&error);
    assert_eq!(failure.reason(), "unknown_error", "{error}");
    assert!(!Attempt::new(1, true).should_retry(&error), "{error}");

    // Bad output still gets its own local retry budget (two immediate retries),
    // but never the transport retry delay or transport attempt count.
    let mut retries = TurnRetries::default();
    let first = retries
        .next(&Attempt::new(1, true), &error)
        .expect("malformed output has a local retry budget");
    assert_eq!(first.delay, Duration::ZERO);
    assert_eq!(first.start_event()["max_attempts"], 3);
    let second = retries
        .next(&retries.attempt(2, true), &error)
        .expect("malformed output allows the second local retry");
    assert_eq!(second.delay, Duration::ZERO);
    assert_eq!(second.start_event()["max_attempts"], 3);
    assert!(retries.next(&retries.attempt(3, true), &error).is_none());
}

#[test]
fn retry_after_is_parsed_from_the_shared_http_failure_text() {
    let error =
        "Chat Completions HTTP 429 Too Many Requests [Retry-After=9]: rate_limit: slow down";
    let failure = GoalFailure::from_message(error);
    assert_eq!(failure.status_code, Some(429));
    assert_eq!(failure.reason(), "retryable");
    assert_eq!(failure.retry_after, Some(9.0));
    assert_eq!(Attempt::delay_for(error), Duration::from_secs(9));
}
