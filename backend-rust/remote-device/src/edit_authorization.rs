//! A controller attests to one reviewed file change on one published target.
use crate::{
    identity::{DeviceInfo, DeviceStore, fingerprint, pair},
    session::Environment,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::{
    digest::{SHA256, digest},
    signature::{self, KeyPair},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum FileVersion {
    Missing,
    Sha256(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditAuthorization {
    pub target: String,
    pub share: Uuid,
    pub activation: Uuid,
    pub binding: Uuid,
    pub call: String,
    pub environment: Environment,
    pub expected: FileVersion,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    pub tool: String,
    pub arguments_sha256: String,
    pub expires_at: u64,
}

const PURPOSE: &str = "astrion.target.file-edit.v1";
pub const VALID_SECONDS: u64 = 90;

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "远程文件编辑授权无效或已过期。",
    )
}

impl EditAuthorization {
    pub fn hash_arguments(args: &Value) -> io::Result<String> {
        Ok(B64.encode(digest(&SHA256, &serde_json::to_vec(args)?)))
    }

    fn message(&self) -> io::Result<Vec<u8>> {
        Ok(serde_json::to_vec(&(PURPOSE, self))?)
    }

    /// Verify against the peer key supplied by authenticated transport. The receiver supplies
    /// the current destination and publication. Untrusted request fields cannot pick the key.
    pub fn verify(
        &self,
        peer_key: &str,
        trusted_fingerprint: &str,
        target: &str,
        share: Uuid,
        activation: Uuid,
        args: &Value,
        now: u64,
        signature_text: &str,
    ) -> io::Result<()> {
        if self.target != target
            || self.share != share
            || self.activation != activation
            || self.call.is_empty()
            || self.call.len() > 512
            || self.binding.is_nil()
            || !matches!(self.tool.as_str(), "write_file" | "edit_file" | "create_skill" | "enter_worktree" | "exit_worktree" | "remote_process" | "remote_child_directory" | "browser_evaluate" | "browser_fill_saved_login")
            || self.expires_at < now
            || self.expires_at > now.saturating_add(VALID_SECONDS)
            || self.arguments_sha256 != Self::hash_arguments(args)?
        {
            return Err(denied());
        }
        let key = B64.decode(peer_key).map_err(|_| denied())?;
        if fingerprint(&key) != trusted_fingerprint {
            return Err(denied());
        }
        let signature = B64.decode(signature_text).map_err(|_| denied())?;
        signature::UnparsedPublicKey::new(&signature::ED25519, key)
            .verify(&self.message()?, &signature)
            .map_err(|_| denied())
    }
}

impl DeviceStore {
    /// Called by the controlling Host after resolving and consuming this file call's approval.
    pub fn sign_file_edit(
        &self,
        device: &DeviceInfo,
        edit: &EditAuthorization,
    ) -> io::Result<String> {
        let secret: Vec<u8> = self
            .db()?
            .query_row(
                "SELECT secret FROM identity WHERE id=? AND relay=?",
                rusqlite::params![device.id, device.relay],
                |r| r.get(0),
            )
            .map_err(io::Error::other)?;
        let key = pair(&secret)?;
        if fingerprint(key.public_key().as_ref()) != device.fingerprint {
            return Err(denied());
        }
        Ok(B64.encode(key.sign(&edit.message()?).as_ref()))
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/edit_authorization.rs"]
mod tests;
