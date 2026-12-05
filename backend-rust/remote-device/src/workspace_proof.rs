//! A fresh proof that the enrolled peer currently offers a specific workspace.
use crate::identity::{DeviceInfo, DeviceStore, fingerprint, pair};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature::{self, KeyPair};
use serde::{Deserialize, Serialize};
use std::io;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Challenge {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<crate::private_read::SealedRead>,
    pub source: String,
    pub device: String,
    pub share: String,
    pub nonce: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<crate::private_read::SealedRead>,
    pub nonce: String,
    pub public_key: String,
    pub signature: String,
}

impl Challenge {
    pub fn valid(&self) -> bool {
        self.source != self.device
            && [&self.source, &self.device, &self.share, &self.nonce]
                .into_iter()
                .all(|id| id.len() <= 36 && Uuid::parse_str(id).is_ok())
    }

    fn message(&self, relay: &str) -> io::Result<Vec<u8>> {
        if !self.valid() {
            return Err(io::Error::other("Invalid workspace challenge"));
        }
        Ok(serde_json::to_vec(&(
            "astrion-workspace-presence-v1",
            relay,
            &self.source,
            &self.device,
            &self.share,
            &self.nonce,
        ))?)
    }

    pub fn verify(&self, relay: &str, expected_fingerprint: &str, proof: &Proof) -> io::Result<()> {
        let key = URL_SAFE_NO_PAD
            .decode(&proof.public_key)
            .map_err(io::Error::other)?;
        let sig = URL_SAFE_NO_PAD
            .decode(&proof.signature)
            .map_err(io::Error::other)?;
        if self.nonce != proof.nonce || key.len() != 32 || fingerprint(&key) != expected_fingerprint
        {
            return Err(io::Error::other("Workspace identity mismatch"));
        }
        signature::UnparsedPublicKey::new(&signature::ED25519, key)
            .verify(&self.message(relay)?, &sig)
            .map_err(|_| io::Error::other("Invalid workspace proof"))
    }
}

impl DeviceStore {
    pub(crate) fn workspace_proof(
        &self,
        info: &DeviceInfo,
        challenge: &Challenge,
    ) -> io::Result<Proof> {
        if challenge.device != info.id {
            return Err(io::Error::other("Unexpected proof recipient"));
        }
        let message = challenge.message(&info.relay)?;
        let secret: Vec<u8> = self
            .db()?
            .query_row(
                "SELECT secret FROM identity WHERE id=? AND relay=?",
                rusqlite::params![info.id, info.relay],
                |r| r.get(0),
            )
            .map_err(io::Error::other)?;
        let key = pair(&secret)?;
        Ok(Proof {
            read: None,
            nonce: challenge.nonce.clone(),
            public_key: URL_SAFE_NO_PAD.encode(key.public_key().as_ref()),
            signature: URL_SAFE_NO_PAD.encode(key.sign(&message).as_ref()),
        })
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/workspace_proof.rs"]
mod tests;
