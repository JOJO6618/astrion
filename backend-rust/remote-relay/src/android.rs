use crate::{Result, invalid};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use url::Url;

/// The deployer chooses the Android signing identity trusted by this relying party.
pub(crate) struct AndroidApp([u8; 32]);

impl AndroidApp {
    pub(crate) fn from_fingerprint(value: &str) -> Result<Self> {
        let value = value.trim();
        let hex = if value.contains(':') {
            let parts: Vec<_> = value.split(':').collect();
            if parts.len() != 32 || parts.iter().any(|s| s.len() != 2) {
                return Err(invalid());
            }
            parts.concat()
        } else {
            value.to_owned()
        };
        if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let mut bytes = [0; 32];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte =
                u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).map_err(|_| invalid())?;
        }
        Ok(Self(bytes))
    }
    pub(crate) fn origin(&self) -> Result<Url> {
        Url::parse(&format!(
            "android:apk-key-hash:{}",
            URL_SAFE_NO_PAD.encode(self.0)
        ))
        .map_err(|_| invalid())
    }
    pub(crate) fn statement(&self) -> Value {
        let fingerprint = self
            .0
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        json!({"relation":["delegate_permission/common.get_login_creds"],"target":{
            "namespace":"android_app","package_name":"com.cyjai.astrion.remote","sha256_cert_fingerprints":[fingerprint]
        }})
    }
}
