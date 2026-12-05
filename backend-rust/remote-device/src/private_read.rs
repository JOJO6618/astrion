//! Authenticated encryption for a workspace text read and its reply. The registered
//! Ed25519 key is converted to X25519 using the standard libsodium conversion.
use crate::{
    identity::{DeviceInfo, DeviceStore, fingerprint},
    workspace_proof::Challenge,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use crypto_box::{
    PublicKey, SalsaBox, SecretKey,
    aead::{Aead, AeadCore, OsRng},
};
use ed25519_dalek::{SigningKey, VerifyingKey, pkcs8::DecodePrivateKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealedRead {
    pub sender: String,
    pub nonce: String,
    pub ciphertext: String,
}

pub(crate) struct ReadCipher {
    cipher: SalsaBox,
    local: String,
    peer: String,
}
fn invalid() -> io::Error {
    io::Error::other("Invalid encrypted workspace read")
}

impl DeviceStore {
    pub(crate) fn read_cipher(&self, info: &DeviceInfo, peer: &str) -> io::Result<ReadCipher> {
        let public: [u8; 32] = B64
            .decode(peer)
            .map_err(|_| invalid())?
            .try_into()
            .map_err(|_| invalid())?;
        let peer_key = VerifyingKey::from_bytes(&public).map_err(|_| invalid())?;
        if peer_key.is_weak() || fingerprint(&public) == info.fingerprint {
            return Err(invalid());
        }
        let private: Vec<u8> = self
            .db()?
            .query_row(
                "SELECT secret FROM identity WHERE relay=? AND id=?",
                rusqlite::params![info.relay, info.id],
                |r| r.get(0),
            )
            .map_err(io::Error::other)?;
        let local = SigningKey::from_pkcs8_der(&private).map_err(|_| invalid())?;
        if fingerprint(local.verifying_key().as_bytes()) != info.fingerprint {
            return Err(invalid());
        }
        Ok(ReadCipher {
            cipher: SalsaBox::new(
                &PublicKey::from(peer_key.to_montgomery().to_bytes()),
                &SecretKey::from(local.to_scalar_bytes()),
            ),
            local: B64.encode(local.verifying_key().as_bytes()),
            peer: peer.into(),
        })
    }
}
impl ReadCipher {
    fn context(relay: &str, c: &Challenge, reply: bool) -> Value {
        json!([
            "astrion.workspace.text.v1",
            relay,
            c.source,
            c.device,
            c.share,
            c.nonce,
            reply
        ])
    }
    pub(crate) fn seal(
        &self,
        relay: &str,
        c: &Challenge,
        reply: bool,
        value: &Value,
    ) -> io::Result<SealedRead> {
        let bytes = serde_json::to_vec(&(Self::context(relay, c, reply), value))?;
        let nonce = SalsaBox::generate_nonce(&mut OsRng);
        let ciphertext = self
            .cipher
            .encrypt(&nonce, bytes.as_slice())
            .map_err(|_| invalid())?;
        Ok(SealedRead {
            sender: self.local.clone(),
            nonce: B64.encode(nonce),
            ciphertext: B64.encode(ciphertext),
        })
    }
    pub(crate) fn open(
        &self,
        relay: &str,
        c: &Challenge,
        reply: bool,
        body: &SealedRead,
    ) -> io::Result<Value> {
        if body.sender != self.peer {
            return Err(invalid());
        }
        let nonce: [u8; 24] = B64
            .decode(&body.nonce)
            .map_err(|_| invalid())?
            .try_into()
            .map_err(|_| invalid())?;
        let ciphertext = B64.decode(&body.ciphertext).map_err(|_| invalid())?;
        let plaintext = self
            .cipher
            .decrypt((&nonce).into(), ciphertext.as_slice())
            .map_err(|_| invalid())?;
        let (context, value): (Value, Value) = serde_json::from_slice(&plaintext)?;
        if context != Self::context(relay, c, reply) {
            return Err(invalid());
        }
        Ok(value)
    }
}
