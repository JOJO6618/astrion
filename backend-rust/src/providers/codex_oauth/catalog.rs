use std::time::{Duration, SystemTime};

use reqwest::{Client, RequestBuilder, StatusCode, header};
use serde_json::Value;

use super::{CodexConfig, DEFAULT_CLIENT_VERSION, VERSION_TIMEOUT, valid_version};

// A long Retry-After defers the sync to a future refresh instead of holding the account lock.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(15);

struct GetFailure {
    reason: String,
    retry: bool,
    after: Option<Duration>,
}

impl From<reqwest::Error> for GetFailure {
    fn from(error: reqwest::Error) -> Self {
        Self {
            retry: error.is_connect() || error.is_timeout() || error.is_body(),
            reason: error.without_url().to_string(),
            after: None,
        }
    }
}

pub(super) enum Reply {
    NotModified,
    Json(Value, Option<String>),
}

async fn get_once(request: RequestBuilder) -> Result<Reply, GetFailure> {
    let response = request.send().await?;
    let status = response.status();
    if status == StatusCode::NOT_MODIFIED {
        return Ok(Reply::NotModified);
    }
    if status != StatusCode::OK {
        let after = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| {
                value
                    .parse::<u64>()
                    .ok()
                    .map(Duration::from_secs)
                    .or_else(|| {
                        httpdate::parse_http_date(value)
                            .ok()
                            .map(|date| date.duration_since(SystemTime::now()).unwrap_or_default())
                    })
            });
        return Err(GetFailure {
            reason: format!("http_{}", status.as_u16()),
            retry: status.is_server_error()
                || matches!(
                    status,
                    StatusCode::REQUEST_TIMEOUT | StatusCode::TOO_MANY_REQUESTS
                ),
            after,
        });
    }
    let etag = response
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let bytes = response.bytes().await?;
    let body = serde_json::from_slice(&bytes).map_err(|error| GetFailure {
        reason: format!("bad_json: {error}"),
        retry: false,
        after: None,
    })?;
    Ok(Reply::Json(body, etag))
}

pub(super) async fn get(request: impl Fn() -> RequestBuilder) -> Result<Reply, String> {
    let mut retries = 0;
    loop {
        match get_once(request()).await {
            Ok(reply) => return Ok(reply),
            Err(error) => {
                let delay = error.after.unwrap_or(Duration::from_secs(1 << retries));
                if !error.retry || retries == 2 || delay > MAX_RETRY_WAIT {
                    return Err(error.reason);
                }
                retries += 1;
                tokio::time::sleep(delay).await;
            }
        }
    }
}

pub(super) async fn discover(config: &CodexConfig, client: &Client) -> Result<String, String> {
    if !config.npm_latest_url.is_empty() {
        let reply = get(|| {
            client
                .get(&config.npm_latest_url)
                .timeout(VERSION_TIMEOUT)
                .header(header::ACCEPT, "application/json")
        })
        .await?;
        if let Reply::Json(body, _) = reply
            && let Some(version) = body["version"]
                .as_str()
                .map(str::trim)
                .filter(|v| valid_version(v))
        {
            return Ok(version.to_owned());
        }
    }
    Err("npm_version_unavailable".into())
}

// Older installs can still have the original default persisted in global settings.
// Only use a configured stable version if it is at least the built-in release.
pub(super) fn bootstrap_version(configured: &str) -> &str {
    fn release(value: &str) -> Option<[u64; 3]> {
        let mut parts = value.split('.');
        let numbers = [
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        ];
        parts.next().is_none().then_some(numbers)
    }
    if release(configured) >= release(DEFAULT_CLIENT_VERSION) {
        configured
    } else {
        DEFAULT_CLIENT_VERSION
    }
}
