use crate::{
    MANIFEST_PATH,
    browser::{BrowserReply, BrowserRequest, MAX_ENVELOPE},
    https_origin,
    identity::{DeviceInfo, DeviceStore, fingerprint, new_key, pair},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{Client, RequestBuilder, StatusCode};
use ring::signature::KeyPair;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, Semaphore};

const CONTROL_LIMIT: usize = 256 * 1024;

async fn json_reply<T: DeserializeOwned>(request: RequestBuilder, limit: usize) -> io::Result<T> {
    json_reply_with_busy_retry(request, limit, 0).await
}

async fn json_reply_with_busy_retry<T: DeserializeOwned>(mut request: RequestBuilder, limit: usize, retries: u32) -> io::Result<T> {
    let mut attempt = 0;
    let mut response = loop {
        let next = (attempt < retries).then(|| request.try_clone()).flatten();
        let response = request.send().await.map_err(io::Error::other)?;
        // 429 is a definite rejection before admission. Never replay a request
        // after a transport failure or an ambiguous timeout.
        if response.status() != StatusCode::TOO_MANY_REQUESTS
            || response.headers().get("x-astrion-rejection").and_then(|value| value.to_str().ok()) != Some("workspace-pre-admission")
            || attempt >= retries || next.is_none()
        {
            break response;
        }
        let seconds = response.headers().get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok()).and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(1 << attempt).clamp(1, 10);
        drop(response);
        let jitter = (uuid::Uuid::new_v4().as_u128() % 250) as u64;
        tokio::time::sleep(Duration::from_millis(seconds * 1000 + jitter)).await;
        request = next.unwrap();
        attempt += 1;
    };
    let status = response.status();
    if !status.is_success() {
        let kind = match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => io::ErrorKind::PermissionDenied,
            _ => io::ErrorKind::Other,
        };
        return Err(io::Error::new(kind, format!("Relay returned {status}")));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(io::Error::other)? {
        if chunk.len() > limit - bytes.len() {
            return Err(io::Error::other("Relay response too large"));
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(io::Error::other)
}

fn text<'a>(value: &'a Value, key: &str) -> io::Result<&'a str> {
    value[key]
        .as_str()
        .ok_or_else(|| io::Error::other("Invalid Relay response"))
}

pub async fn enroll(
    client: &Client,
    store: &DeviceStore,
    origin: &str,
    name: &str,
    role: &str,
    code: &str,
) -> io::Result<DeviceInfo> {
    if store.info()?.is_some() {
        return Err(io::Error::other("Device already paired"));
    }
    let url = https_origin(origin)?;
    let origin = url.origin().ascii_serialization();
    let manifest: Value = json_reply(
        client.get(url.join(MANIFEST_PATH).map_err(io::Error::other)?),
        CONTROL_LIMIT,
    )
    .await?;
    if manifest["product"] != "astrion" || manifest["protocol"] != 1 || manifest["role"] != "relay"
    {
        return Err(io::Error::other("Unsupported Relay"));
    }
    let private = new_key()?;
    let key = pair(&private)?;
    let public_key = key.public_key().as_ref();
    let fingerprint = fingerprint(public_key);
    let data: Value = json_reply(
        client.post(format!("{origin}/device/enroll")).json(&json!({
            "name":name, "kind":role, "code":code, "public_key":URL_SAFE_NO_PAD.encode(public_key),
        })),
        CONTROL_LIMIT,
    )
    .await?;
    let id = text(&data, "id")?;
    if uuid::Uuid::parse_str(id).is_err() || text(&data, "fingerprint")? != fingerprint {
        return Err(io::Error::other("Device identity mismatch"));
    }
    store.save_binding(&origin, id, name, role, &private)?;
    Ok(DeviceInfo {
        relay: origin,
        id: id.into(),
        name: name.into(),
        role: role.into(),
        fingerprint,
    })
}

#[derive(Clone)]
pub struct DeviceLink {
    client: Client,
    store: DeviceStore,
    info: DeviceInfo,
    token: Arc<Mutex<Option<(Instant, String)>>>,
    workspace_requests: Arc<Semaphore>,
    background_requests: Arc<Semaphore>,
}

impl DeviceLink {
    pub fn new(client: Client, store: DeviceStore) -> io::Result<Self> {
        let info = store
            .info()?
            .ok_or_else(|| io::Error::other("Pair this device first"))?;
        Ok(Self {
            client,
            store,
            info,
            token: Default::default(),
            workspace_requests: Arc::new(Semaphore::new(6)),
            background_requests: Arc::new(Semaphore::new(1)),
        })
    }

    pub fn identity(&self) -> &DeviceInfo {
        &self.info
    }

    async fn session(&self) -> io::Result<String> {
        let mut cached = self.token.lock().await;
        if let Some((born, token)) = cached.as_ref() {
            if born.elapsed() < Duration::from_secs(120) {
                return Ok(token.clone());
            }
        }
        let origin = &self.info.relay;
        let data: Value = json_reply(
            self.client
                .post(format!("{origin}/device/challenge"))
                .json(&json!({"id":self.info.id})),
            CONTROL_LIMIT,
        )
        .await?;
        let challenge = text(&data, "challenge")?;
        if challenge.len() != 43 {
            return Err(io::Error::other("Invalid Relay challenge"));
        }
        let signature = self.store.sign(&self.info, challenge)?;
        let proof: Value = json_reply(
            self.client
                .post(format!("{origin}/device/prove"))
                .json(&json!({
                    "id":self.info.id, "challenge":challenge, "signature": signature,
                })),
            CONTROL_LIMIT,
        )
        .await?;
        let token = text(&proof, "token")?;
        if token.len() != 43 {
            return Err(io::Error::other("Invalid session credential"));
        }
        *cached = Some((Instant::now(), token.into()));
        Ok(token.into())
    }

    async fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &impl Serialize,
        limit: usize,
    ) -> io::Result<T> {
        let token = self.session().await?;
        let endpoint = format!("{}{path}", self.info.relay);
        let result = json_reply_with_busy_retry(
            self.client.post(endpoint).bearer_auth(&token).json(body),
            limit,
            if path == "/device/workspace/verify" { 3 } else { 0 },
        )
        .await;
        if result
            .as_ref()
            .is_err_and(|err| err.kind() == io::ErrorKind::PermissionDenied)
        {
            let mut cached = self.token.lock().await;
            if cached
                .as_ref()
                .is_some_and(|(_, current)| current == &token)
            {
                *cached = None;
            }
        }
        result
    }

    pub async fn heartbeat(&self, read: impl Fn(&str, &Value) -> Value) -> io::Result<()> {
        let shares = self
            .store
            .shares()?
            .into_iter()
            .map(|s| json!({"id":s.id,"name":s.name}))
            .collect::<Vec<_>>();
        self.publish_shares(
            &shares,
            read,
            |id| Ok(self.store.shares()?.iter().any(|s| s.id == id)),
        )
        .await
    }

    pub async fn publish_shares(
        &self,
        shares: &[Value],
        read: impl Fn(&str, &Value) -> Value,
        still_shared: impl Fn(&str) -> io::Result<bool>,
    ) -> io::Result<()> {
        use crate::workspace_proof::Challenge;
        #[derive(Deserialize)]
        struct Heartbeat {
            #[serde(default)]
            verify: Vec<Challenge>,
        }
        // Drain a full batch immediately instead of waiting another 12s Host tick.
        // Bound one turn to the Relay's per-device queue capacity.
        for _ in 0..8 {
            let reply = self
                .post::<Heartbeat>(
                    "/device/heartbeat",
                    &json!({"shares":shares}),
                    CONTROL_LIMIT,
                )
                .await?;
            let received = reply.verify.len();
            for challenge in reply.verify.into_iter().take(8) {
                if challenge.valid()
                    && challenge.device == self.info.id
                    && still_shared(&challenge.share)?
                {
                    let mut proof = self.store.workspace_proof(&self.info, &challenge)?;
                    if let Some(packet) = &challenge.read {
                        let cipher = self.store.read_cipher(&self.info, &packet.sender)?;
                        let mut args = cipher.open(&self.info.relay, &challenge, false, packet)?;
                        let context = args.as_object_mut().ok_or_else(|| io::Error::other("Invalid project request"))?;
                        context.insert("_peer".into(), json!(packet.sender));
                        context.insert("_recipient".into(), json!(self.info.id));
                        let value = read(&challenge.share, &args);
                        if !still_shared(&challenge.share)? {
                            continue;
                        }
                        proof.read = Some(cipher.seal(&self.info.relay, &challenge, true, &value)?);
                    }
                    // A controller may have disconnected while this heartbeat was in flight.
                    if let Err(error) = self.post::<Value>("/device/workspace/proof", &proof, CONTROL_LIMIT).await
                        && error.kind() != io::ErrorKind::PermissionDenied
                    {
                        return Err(error);
                    }
                }
            }
            if received < 8 { break; }
            tokio::task::yield_now().await;
        }
        Ok(())
    }

    pub async fn verify_workspace(&self, target: &RemoteWorkspace) -> io::Result<String> {
        use crate::workspace_proof::{Challenge, Proof};
        let _permit = self.workspace_requests.acquire().await.map_err(io::Error::other)?;
        let challenge = Challenge {
            read: None,
            source: self.info.id.clone(),
            device: target.device.clone(),
            share: target.share.clone(),
            nonce: uuid::Uuid::new_v4().simple().to_string(),
        };
        let proof: Proof = self
            .post("/device/workspace/verify", &challenge, CONTROL_LIMIT)
            .await?;
        challenge.verify(&self.info.relay, &target.fingerprint, &proof)?;
        Ok(proof.public_key)
    }

    pub async fn read_workspace(
        &self,
        target: &RemoteWorkspace,
        peer_key: &str,
        args: &Value,
    ) -> io::Result<Value> {
        use crate::workspace_proof::{Challenge, Proof};
        // Background cleanup waits here before it can consume an interactive slot.
        let _background = if matches!(args["operation"].as_str(), Some("browser_keepalive" | "browser_release" | "browser_close_tabs")) {
            Some(self.background_requests.acquire().await.map_err(io::Error::other)?)
        } else { None };
        let _permit = self.workspace_requests.acquire().await.map_err(io::Error::other)?;
        let mut challenge = Challenge {
            source: self.info.id.clone(),
            device: target.device.clone(),
            share: target.share.clone(),
            nonce: uuid::Uuid::new_v4().simple().to_string(),
            read: None,
        };
        let cipher = self.store.read_cipher(&self.info, peer_key)?;
        challenge.read = Some(cipher.seal(&self.info.relay, &challenge, false, args)?);
        let proof: Proof = self
            .post("/device/workspace/verify", &challenge, 1024 * 1024)
            .await?;
        challenge.verify(&self.info.relay, &target.fingerprint, &proof)?;
        cipher.open(
            &self.info.relay,
            &challenge,
            true,
            proof
                .read
                .as_ref()
                .ok_or_else(|| io::Error::other("Peer does not support encrypted reads"))?,
        )
    }

    pub async fn directory(&self) -> io::Result<Vec<RemoteWorkspace>> {
        Ok(self.account_directory().await?.workspaces)
    }

    pub async fn account_directory(&self) -> io::Result<AccountDirectory> {
        self.post("/device/directory", &json!({}), 1024 * 1024)
            .await
    }

    pub async fn next_web_request(&self) -> io::Result<Option<BrowserRequest>> {
        #[derive(Deserialize)]
        struct Inbox {
            request: Option<BrowserRequest>,
        }
        Ok(self
            .post::<Inbox>("/device/web/pull", &json!({}), MAX_ENVELOPE)
            .await?
            .request)
    }

    pub async fn reply_to_browser(&self, response: &BrowserReply) -> io::Result<()> {
        self.post::<Value>("/device/web/done", response, CONTROL_LIMIT)
            .await?;
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
pub struct AccountDirectory {
    // Protocol v1 Relays shipped before device discovery supplied only workspaces.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devices: Option<Vec<PeerDevice>>,
    pub workspaces: Vec<RemoteWorkspace>,
}

#[derive(Deserialize, Serialize)]
pub struct PeerDevice {
    pub device: String,
    pub device_name: String,
    pub online: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct RemoteWorkspace {
    pub device: String,
    pub fingerprint: String,
    pub share: String,
    pub device_name: String,
    pub name: String,
}

#[cfg(test)]
#[path = "../../../test/2026-12-06_RemoteWindowsVerification/link_retry.rs"]
mod busy_retry_tests;
