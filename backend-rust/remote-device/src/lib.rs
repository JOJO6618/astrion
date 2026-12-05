//! Shared identity and device-side policy for Astrion Remote.
pub mod catalog;
pub mod edit_authorization;
pub mod private_read;
mod project_state;
pub use project_state::project_call_hash;
pub mod identity;
pub mod session;
pub mod link;
pub mod transport;
pub mod workspace_proof;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;
use url::Url;

pub const MANIFEST_PATH: &str = "/.well-known/astrion-remote";
pub const DISCONNECT: &str = "@disconnect";
pub fn manifest(role: &str) -> Value {
    json!({"product":"astrion","role":role,"protocol":1})
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ExecutionPolicy {
    pub allow_direct: bool,
    pub allow_single_full_access: bool,
}
impl ExecutionPolicy {
    pub fn check(&self, direct: bool, single_full_access: bool) -> io::Result<()> {
        if (direct && !self.allow_direct) || (single_full_access && !self.allow_single_full_access)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Remote device policy denied this request",
            ));
        }
        Ok(())
    }
}

pub fn https_origin(input: &str) -> io::Result<Url> {
    let input = input.trim();
    let authority = input.split_once("://").map_or(input, |(_, rest)| rest);
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.is_empty()
        || authority.ends_with(':')
        || authority.contains(['/', '\\', '@', '?', '#'])
        || authority
            .chars()
            .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Enter an HTTPS server name and optional port",
        ));
    }
    let address = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let parsed = Url::parse(&address).map_err(io::Error::other)?;
    if parsed.scheme() != "https"
        || parsed.port() == Some(0)
        || parsed.host().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.path() != "/"
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "An HTTPS origin is required",
        ));
    }
    Ok(parsed)
}
pub mod browser;
