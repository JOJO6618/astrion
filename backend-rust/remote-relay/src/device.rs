use crate::{Result, denied, hash, invalid, now, secret, web::App};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, header::AUTHORIZATION},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{digest, signature};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) async fn invite(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>> {
    let user = app.reg.user(&headers)?;
    Ok(Json(json!({"code":app.reg.invite(&user)?})))
}
pub(crate) async fn enrollment(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>> {
    let user = app.reg.user(&headers)?;
    let code = secret()?;
    let db = app.reg.db()?;
    db.execute("DELETE FROM enrollments WHERE expires<=?", [now()])?;
    db.execute(
        "INSERT INTO enrollments VALUES(?,?,?)",
        params![hash(&code), user.id, now() + 300],
    )?;
    Ok(Json(json!({"code":code,"expires_in":300})))
}
#[derive(Deserialize)]
pub(crate) struct Enrollment {
    name: String,
    kind: String,
    code: String,
    public_key: String,
}
pub(crate) async fn enroll(
    State(app): State<App>,
    Json(body): Json<Enrollment>,
) -> Result<Json<Value>> {
    app.attempts.take("enrollment", 100)?;
    let name = body.name.trim();
    if name.is_empty()
        || name.len() > 120
        || name.chars().any(char::is_control)
        || !matches!(body.kind.as_str(), "host" | "runner")
    {
        return Err(invalid());
    }
    let key = URL_SAFE_NO_PAD
        .decode(body.public_key)
        .map_err(|_| invalid())?;
    if key.len() != 32 {
        return Err(invalid());
    }
    let mut db = app.reg.db()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let owner: String = tx
        .query_row(
            "DELETE FROM enrollments WHERE code=? AND expires>? RETURNING owner",
            params![hash(&body.code), now()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(denied)?;
    tx.execute(
        "DELETE FROM devices WHERE approved=0 AND expires<=?",
        [now()],
    )?;
    let id = Uuid::new_v4().simple().to_string();
    if tx.execute(
        "INSERT OR IGNORE INTO devices(id,owner,name,kind,public_key,expires) VALUES(?,?,?,?,?,?)",
        params![id, owner, name, body.kind, key, now() + 300],
    )? != 1
    {
        return Err(denied());
    }
    tx.commit()?;
    Ok(Json(json!({"id":id,"fingerprint":fingerprint(&key)})))
}
fn fingerprint(key: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, key).as_ref())
}
pub(crate) async fn me(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>> {
    let user = app.reg.user(&headers)?;
    let db = app.reg.db()?;
    let mut query=db.prepare("SELECT id,name,kind,approved,seen,public_key FROM devices WHERE owner=? AND (approved=1 OR expires>?) ORDER BY name,id")?;
    let rows=query.query_map(params![user.id,now()],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"kind":r.get::<_,String>(2)?,"approved":r.get::<_,bool>(3)?,"online":r.get::<_,i64>(4)?>now()-45,"fingerprint":fingerprint(&r.get::<_,Vec<u8>>(5)?)})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Json(
        json!({"name":user.name,"admin":user.admin,"devices":rows}),
    ))
}
pub(crate) async fn approve(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let user = app.reg.user(&headers)?;
    if app.reg.db()?.execute(
        "UPDATE devices SET approved=1 WHERE id=? AND owner=? AND (approved=1 OR expires>?)",
        params![id, user.id, now()],
    )? != 1
    {
        return Err(denied());
    }
    Ok(Json(json!({"ok":true})))
}
pub(crate) async fn revoke(
    State(app): State<App>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Value>> {
    let user = app.reg.user(&headers)?;
    if app.reg.db()?.execute(
        "DELETE FROM devices WHERE id=? AND owner=?",
        params![id, user.id],
    )? != 1
    {
        return Err(denied());
    }
    Ok(Json(json!({"ok":true})))
}
#[derive(Deserialize)]
pub(crate) struct DeviceId {
    id: String,
}
pub(crate) async fn challenge(
    State(app): State<App>,
    Json(body): Json<DeviceId>,
) -> Result<Json<Value>> {
    app.attempts.take("device/challenge", 600)?;
    let challenge = secret()?;
    let db = app.reg.db()?;
    db.execute("DELETE FROM challenges WHERE expires<=?", [now()])?;
    if db.execute("INSERT INTO challenges SELECT ?,id,? FROM devices WHERE id=? AND approved=1 AND (SELECT count(*) FROM challenges WHERE device=devices.id)<32",params![challenge,now()+60,body.id])?!=1 {return Err(denied());}
    Ok(Json(json!({"challenge":challenge})))
}
#[derive(Deserialize)]
pub(crate) struct Proof {
    id: String,
    challenge: String,
    signature: String,
}
pub(crate) async fn prove(State(app): State<App>, Json(body): Json<Proof>) -> Result<Json<Value>> {
    let sig = URL_SAFE_NO_PAD
        .decode(body.signature)
        .map_err(|_| invalid())?;
    let mut db = app.reg.db()?;
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let key: Vec<u8> = tx
        .query_row(
            "SELECT public_key FROM devices WHERE approved=1 AND id=?",
            [&body.id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(denied)?;
    if tx.execute(
        "DELETE FROM challenges WHERE id=? AND device=? AND expires>?",
        params![body.challenge, body.id, now()],
    )? != 1
    {
        return Err(denied());
    }
    let data = format!(
        "astrion-device-v1\n{}\n{}\n{}",
        app.origin, body.id, body.challenge
    );
    if signature::UnparsedPublicKey::new(&signature::ED25519, &key)
        .verify(data.as_bytes(), &sig)
        .is_err()
    {
        tx.commit()?;
        return Err(denied());
    }
    let token = secret()?;
    tx.execute("DELETE FROM links WHERE expires<=?", [now()])?;
    tx.execute(
        "INSERT INTO links VALUES(?,?,?)",
        params![hash(&token), body.id, now() + 180],
    )?;
    tx.commit()?;
    Ok(Json(json!({"token":token,"expires_in":180})))
}
pub(crate) fn authenticated(app: &App, headers: &HeaderMap) -> Result<String> {
    let token = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.len() == 43)
        .ok_or_else(denied)?;
    let db = app.reg.db()?;
    let id:String=db.query_row("SELECT d.id FROM links l JOIN devices d ON d.id=l.device WHERE l.code=? AND l.expires>? AND d.approved=1",params![hash(token),now()],|r|r.get(0)).optional()?.ok_or_else(denied)?;
    db.execute("UPDATE devices SET seen=? WHERE id=?", params![now(), id])?;
    Ok(id)
}
