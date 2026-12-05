use crate::{Error, Result, denied, device::authenticated, internal, invalid, now, web::App};
use astrion_remote_device::workspace_proof::{Challenge, Proof};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use rusqlite::params;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::Mutex, time::Duration};
use tokio::sync::oneshot;

#[derive(Default)]
pub(crate) struct Pending(Mutex<HashMap<String, (Challenge, oneshot::Sender<Proof>)>>);

impl Pending {
    pub(crate) fn for_device(&self, app: &App, id: &str) -> Result<Vec<Challenge>> {
        let mut queue = self.0.lock().map_err(|_| internal())?;
        queue.retain(|_, (_, tx)| !tx.is_closed());
        let mut requests = Vec::new();
        let mut revoked = Vec::new();
        for (challenge, _) in queue.values().filter(|(challenge, _)| challenge.device == id) {
            // Pairing or publication may have been withdrawn since the request was queued.
            match available(app, challenge) {
                Ok(()) => requests.push(challenge.clone()),
                Err(error) if error.0 == StatusCode::FORBIDDEN => revoked.push(challenge.nonce.clone()),
                Err(error) => return Err(error),
            }
        }
        for nonce in revoked {
            queue.remove(&nonce);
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
        params![c.source, c.device, now() - 45, c.share],
        |r| r.get(0),
    )?;
    if !found {
        return Err(denied());
    }
    Ok(())
}

pub(crate) async fn request(
    State(app): State<App>,
    headers: HeaderMap,
    Json(c): Json<Challenge>,
) -> Result<Json<Proof>> {
    if !c.valid() {
        return Err(invalid());
    }
    if authenticated(&app, &headers)? != c.source {
        return Err(denied());
    }
    available(&app, &c)?;
    if let Some(body) = &c.read {
        use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
        let key: Vec<u8> = app.reg.db()?.query_row(
            "SELECT public_key FROM devices WHERE approved=1 AND id=?",
            [&c.source],
            |r| r.get(0),
        )?;
        if body.sender != URL_SAFE_NO_PAD.encode(key)
            || body.nonce.len() != 32
            || body.ciphertext.len() > 16384
        {
            return Err(denied());
        }
    }
    let (tx, wait) = oneshot::channel();
    {
        let mut queue = app.proofs.0.lock().map_err(|_| internal())?;
        queue.retain(|_, (_, tx)| !tx.is_closed());
        if queue.contains_key(&c.nonce)
            || queue.len() >= 512
            || queue
                .values()
                .filter(|(p, _)| p.device == c.device || p.source == c.source)
                .count()
                >= 8
        {
            return Err(Error(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many pending workspace verifications",
            ));
        }
        queue.insert(c.nonce.clone(), (c.clone(), tx));
    }
    let proof = tokio::time::timeout(Duration::from_secs(24), wait)
        .await
        .map_err(|_| {
            Error(
                StatusCode::GATEWAY_TIMEOUT,
                "Workspace verification timed out",
            )
        })?
        .map_err(|_| denied())?;
    if authenticated(&app, &headers)? != c.source {
        return Err(denied());
    }
    available(&app, &c)?;
    Ok(Json(proof))
}

pub(crate) async fn reply(
    State(app): State<App>,
    headers: HeaderMap,
    Json(proof): Json<Proof>,
) -> Result<Json<Value>> {
    let id = authenticated(&app, &headers)?;
    if proof.signature.len() != 86 || proof.public_key.len() != 43 {
        return Err(invalid());
    }
    let mut queue = app.proofs.0.lock().map_err(|_| internal())?;
    if !queue.get(&proof.nonce).is_some_and(|(c, _)| c.device == id) {
        return Err(denied());
    }
    let (_, tx) = queue.remove(&proof.nonce).ok_or_else(denied)?;
    tx.send(proof).map_err(|_| denied())?;
    Ok(Json(json!({"ok":true})))
}
