//! Account and device registry for a user-operated Astrion Relay.
mod account;
mod android;
mod device;
mod site;
mod store;
mod web;

pub use store::Registry;
pub use web::{router, router_with_android};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct Error(StatusCode, &'static str);
pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}
impl std::error::Error for Error {}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut response = (self.0, Json(json!({"error": self.1}))).into_response();
        if self.0 == StatusCode::TOO_MANY_REQUESTS {
            response.headers_mut().insert(axum::http::header::RETRY_AFTER, axum::http::HeaderValue::from_static("1"));
            if self.1 == "Too many pending workspace verifications" {
                response.headers_mut().insert("x-astrion-rejection", axum::http::HeaderValue::from_static("workspace-pre-admission"));
            }
        }
        response
    }
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        internal()
    }
}
fn internal() -> Error {
    Error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Storage or identity service unavailable",
    )
}
fn invalid() -> Error {
    Error(StatusCode::BAD_REQUEST, "Invalid request")
}
fn denied() -> Error {
    Error(StatusCode::FORBIDDEN, "Access denied")
}
fn unauthorized() -> Error {
    Error(StatusCode::UNAUTHORIZED, "Authentication required")
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn secret() -> Result<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| internal())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn hash(value: &str) -> Vec<u8> {
    digest::digest(&digest::SHA256, value.as_bytes())
        .as_ref()
        .to_vec()
}
mod broker;
mod browser;
mod directory;
mod workspace_proof;
