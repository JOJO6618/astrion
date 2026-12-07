use crate::{Error, Result, denied, device::authenticated, internal, invalid, now, web::App};
use astrion_remote_device::workspace_proof::{Challenge, Proof};
use axum::{Json, extract::State, http::{HeaderMap, StatusCode}};
use rusqlite::params;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};
use tokio::sync::oneshot;

struct Waiting {
    challenge: Challenge,
    reply: oneshot::Sender<Proof>,
    queued: Instant,
}

#[derive(Default)]
pub(crate) struct Pending(Mutex<HashMap<String, Waiting>>);

impl Pending {
    pub(crate) fn for_device(&self, app: &App, id: &str) -> Result<Vec<Challenge>> {
        let mut pending = {
            let mut queue = self.0.lock().map_err(|_| internal())?;
            queue.retain(|_, item| !item.reply.is_closed());
            queue.values().filter(|item| item.challenge.device == id)
                .map(|item| (item.queued, item.challenge.clone())).collect::<Vec<_>>()
        };
        // Do not hold the queue lock while checking the registry. Serve oldest
        // first so bursts cannot starve earlier requests until their deadline.
        pending.sort_by_key(|(queued, _)| *queued);
        let mut requests = Vec::new();
        let mut revoked = Vec::new();
        for (queued, challenge) in pending {
            match available(app, &challenge) {
                // Eight encrypted challenges fit the device's 256 KiB control budget.
                Ok(()) if requests.len() < 8 => requests.push(challenge),
                Ok(()) => {},
                Err(error) if error.0 == StatusCode::FORBIDDEN => revoked.push((queued, challenge.nonce)),
                Err(error) => return Err(error),
            }
            // Still scan the tail for revoked requests so a full batch cannot
            // hold their controllers until the verification timeout.
        }
        if !revoked.is_empty() {
            let mut queue = self.0.lock().map_err(|_| internal())?;
            for (queued, nonce) in revoked {
                if queue.get(&nonce).is_some_and(|item| item.queued == queued) { queue.remove(&nonce); }
            }
        }
        Ok(requests)
    }
}

fn available(app: &App, c: &Challenge) -> Result<()> {
    let found: bool = app.reg.db()?.query_row(
        "SELECT EXISTS(SELECT 1 FROM devices a
        JOIN devices b ON a.owner=b.owner JOIN shares s ON s.device=b.id
        WHERE a.id=? AND b.id=? AND a.id<>b.id AND a.approved=1 AND b.approved=1
        AND b.seen>? AND s.share=?)",
        params![c.source, c.device, now() - 45, c.share], |r| r.get(0),
    )?;
    if !found { return Err(denied()); }
    Ok(())
}

pub(crate) async fn request(State(app): State<App>, headers: HeaderMap, Json(c): Json<Challenge>) -> Result<Json<Proof>> {
    if !c.valid() { return Err(invalid()); }
    if authenticated(&app, &headers)? != c.source { return Err(denied()); }
    available(&app, &c)?;
    if let Some(body) = &c.read {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let key: Vec<u8> = app.reg.db()?.query_row(
            "SELECT public_key FROM devices WHERE approved=1 AND id=?", [&c.source], |r| r.get(0),
        )?;
        if body.sender != URL_SAFE_NO_PAD.encode(key) || body.nonce.len() != 32 || body.ciphertext.len() > 16384 {
            return Err(denied());
        }
    }
    let (tx, wait) = oneshot::channel();
    {
        let mut queue = app.proofs.0.lock().map_err(|_| internal())?;
        queue.retain(|_, item| !item.reply.is_closed());
        if queue.contains_key(&c.nonce) {
            return Err(Error(StatusCode::CONFLICT, "Workspace verification already pending"));
        }
        if queue.len() >= 512
            || queue.values().filter(|item| item.challenge.device == c.device && item.challenge.source == c.source).count() >= 32
            || queue.values().filter(|item| item.challenge.device == c.device).count() >= 64
            || queue.values().filter(|item| item.challenge.source == c.source).count() >= 64
        {
            return Err(Error(StatusCode::TOO_MANY_REQUESTS, "Too many pending workspace verifications"));
        }
        queue.insert(c.nonce.clone(), Waiting { challenge: c.clone(), reply: tx, queued: Instant::now() });
    }
    let proof = tokio::time::timeout(Duration::from_secs(24), wait).await
        .map_err(|_| Error(StatusCode::GATEWAY_TIMEOUT, "Workspace verification timed out"))?
        .map_err(|_| denied())?;
    if authenticated(&app, &headers)? != c.source { return Err(denied()); }
    available(&app, &c)?;
    Ok(Json(proof))
}

pub(crate) async fn reply(State(app): State<App>, headers: HeaderMap, Json(proof): Json<Proof>) -> Result<Json<Value>> {
    let id = authenticated(&app, &headers)?;
    if proof.signature.len() != 86 || proof.public_key.len() != 43 { return Err(invalid()); }
    let mut queue = app.proofs.0.lock().map_err(|_| internal())?;
    if !queue.get(&proof.nonce).is_some_and(|item| item.challenge.device == id) { return Err(denied()); }
    let item = queue.remove(&proof.nonce).ok_or_else(denied)?;
    item.reply.send(proof).map_err(|_| denied())?;
    Ok(Json(json!({"ok":true})))
}
