//! Browser requests are addressed to the paired Host's in-process HTTP service.
//! There is deliberately no user-supplied upstream hostname or TCP port.
use serde::{Deserialize, Serialize};

pub const MAX_BODY: usize = 16 * 1024 * 1024;
pub const MAX_ENVELOPE: usize = MAX_BODY * 4 / 3 + 128 * 1024;
#[derive(Clone, Serialize, Deserialize)]
pub struct BrowserRequest {
    pub id: String,
    pub session: String,
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}
#[derive(Serialize, Deserialize)]
pub struct BrowserReply {
    pub id: String,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}
pub fn request_header(name: &str) -> bool {
    matches!(
        name,
        "accept"
            | "accept-language"
            | "content-type"
            | "range"
            | "if-none-match"
            | "x-csrf-token"
            | "x-astrion-workspace-id"
            | "x-requested-with"
    )
}
pub fn response_header(name: &str) -> bool {
    matches!(
        name,
        "content-type"
            | "content-disposition"
            | "content-range"
            | "content-encoding"
            | "accept-ranges"
            | "etag"
            | "cache-control"
            | "location"
            | "content-security-policy"
            | "x-content-type-options"
            | "x-frame-options"
            | "permissions-policy"
            | "cross-origin-opener-policy"
            | "cross-origin-resource-policy"
            | "referrer-policy"
            | "retry-after"
    )
}
pub fn valid_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains('\\')
        && !path.chars().any(char::is_control)
        && path.len() <= 16_384
}
