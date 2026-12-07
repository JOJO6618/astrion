use crate::{Result, device::authenticated, internal, invalid, now, web::App};
use axum::{Json, extract::State, http::HeaderMap};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::digest;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Deserialize)]
pub(crate) struct Published {
    #[serde(default)]
    shares: Vec<Share>,
}
#[derive(Deserialize)]
struct Share {
    id: String,
    name: String,
}
pub(crate) async fn publish(
    State(app): State<App>,
    headers: HeaderMap,
    body: Option<Json<Published>>,
) -> Result<Json<Value>> {
    let id = authenticated(&app, &headers)?;
    if let Some(Json(body)) = body {
        if body.shares.len() > 256 {
            return Err(invalid());
        }
        let mut distinct = HashSet::new();
        for share in &body.shares {
            if Uuid::parse_str(&share.id).is_err()
                || share.name.trim().is_empty()
                || share.name.len() > 120
                || share.name.chars().any(char::is_control)
                || !distinct.insert(&share.id)
            {
                return Err(invalid());
            }
        }
        let mut db = app.reg.db()?;
        let tx = db.transaction()?;
        tx.execute("DELETE FROM shares WHERE device=?", [&id])?;
        for share in body.shares {
            tx.execute(
                "INSERT INTO shares VALUES(?,?,?)",
                params![id, share.id, share.name],
            )?;
        }
        tx.commit()?;
    }
    let mut response = json!({"id":id,"online":true});
    let pending = app.proofs.for_device(&app, &id)?;
    if !pending.is_empty() { response["verify"] = json!(pending); }
    Ok(Json(response))
}
pub(crate) async fn list(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>> {
    let source = authenticated(&app, &headers)?;
    let mut db = app.reg.db()?;
    let snapshot = db.transaction()?;
    let online_since = now() - 45;
    let devices = {
        let mut query = snapshot.prepare(
            "SELECT d.id, d.name, d.seen > ?2 FROM devices me
             JOIN devices d ON d.owner = me.owner AND d.id <> me.id
             WHERE me.id = ?1 AND me.approved = 1 AND d.approved = 1
             ORDER BY d.name, d.id",
        )?;
        query.query_map(params![source, online_since], |row| {
            Ok(json!({"device": row.get::<_, String>(0)?, "device_name": row.get::<_, String>(1)?,
                      "online": row.get::<_, bool>(2)?}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    // Keep the existing flat workspace projection for installed clients. Both arrays
    // use the same SQLite snapshot and heartbeat cutoff during concurrent withdrawals.
    let entries = {
        let mut query = snapshot.prepare(
            "SELECT d.id, d.name, d.public_key, s.share, s.name FROM devices me
             JOIN devices d ON me.owner = d.owner AND d.id <> me.id
             JOIN shares s ON s.device = d.id
             WHERE me.id = ?1 AND me.approved = 1 AND d.approved = 1 AND d.seen > ?2
             ORDER BY d.name, s.name, d.id, s.share LIMIT 1025",
        )?;
        query.query_map(params![source, online_since], |row| {
            let key = row.get::<_, Vec<u8>>(2)?;
            let fingerprint = URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, &key));
            Ok(json!({"device":row.get::<_,String>(0)?,"device_name":row.get::<_,String>(1)?,
                "fingerprint":fingerprint,"share":row.get::<_,String>(3)?,"name":row.get::<_,String>(4)?}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?
    };
    if entries.len() > 1024 {
        return Err(internal());
    }
    snapshot.commit()?;
    Ok(Json(json!({"devices":devices,"workspaces":entries})))
}
