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
    Ok(Json(json!({"id":id,"online":true})))
}
pub(crate) async fn list(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>> {
    let source = authenticated(&app, &headers)?;
    let db = app.reg.db()?;
    let mut query=db.prepare("SELECT d.id,d.name,d.public_key,s.share,s.name FROM devices me JOIN devices d ON me.owner=d.owner AND d.id<>me.id JOIN shares s ON s.device=d.id WHERE me.id=? AND me.approved=1 AND d.approved=1 AND d.seen>? ORDER BY d.name,s.name,d.id,s.share LIMIT 1025")?;
    let entries=query.query_map(params![source,now()-45],|r|{
        let bytes=r.get::<_,Vec<u8>>(2)?;
        Ok(json!({"device":r.get::<_,String>(0)?,"device_name":r.get::<_,String>(1)?,"fingerprint":URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256,&bytes).as_ref()),"share":r.get::<_,String>(3)?,"name":r.get::<_,String>(4)?}))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    if entries.len() > 1024 {
        return Err(internal());
    }
    Ok(Json(json!({"workspaces":entries})))
}
