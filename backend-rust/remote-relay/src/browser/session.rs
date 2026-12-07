use super::*;
use crate::store::cookie;
use rusqlite::{OptionalExtension, params};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS web_tickets(
    code BLOB PRIMARY KEY, device TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    login BLOB NOT NULL REFERENCES sessions(code) ON DELETE CASCADE, expires INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS web_sessions(
    handle TEXT PRIMARY KEY, code BLOB UNIQUE NOT NULL, device TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    login BLOB NOT NULL REFERENCES sessions(code) ON DELETE CASCADE);
CREATE TABLE IF NOT EXISTS web_static_grants(
    code BLOB PRIMARY KEY, handle TEXT UNIQUE NOT NULL REFERENCES web_sessions(handle) ON DELETE CASCADE);";

pub(crate) fn setup(reg: &crate::Registry) -> Result<()> {
    reg.db()?.execute_batch(SCHEMA)?;
    Ok(())
}

fn login(headers: &HeaderMap) -> Result<Vec<u8>> {
    Ok(hash(
        cookie(headers, "__Host-astrion_relay").ok_or_else(denied)?,
    ))
}

pub(super) fn cookie_name(device: &str) -> String {
    format!("__Host-astrion_web_{device}")
}

pub(crate) async fn ticket(
    State(app): State<App>,
    headers: HeaderMap,
    Path(device): Path<String>,
) -> Result<Json<Value>> {
    let owner = app.reg.user(&headers)?;
    let code = secret()?;
    let db = app.reg.db()?;
    db.execute("DELETE FROM web_tickets WHERE expires<=?", [now()])?;
    let inserted = db.execute(
        "INSERT INTO web_tickets SELECT ?,id,?,? FROM devices WHERE id=? AND owner=? AND approved=1 AND kind='host' AND seen>?",
        params![hash(&code), login(&headers)?, now()+60, device, owner.id, now()-45],
    )?;
    if inserted != 1 {
        return Err(denied());
    }
    Ok(Json(
        json!({"url": format!("{}/d/{device}/.astrion/open#{code}",app.origin)}),
    ))
}

pub(super) fn claim(app: &App, device: &str, code: &str, headers: &HeaderMap) -> Result<Response> {
    let login = login(headers)?;
    let name = cookie_name(device);
    let token = secret()?;
    let mut db = app.reg.db()?;
    let tx = db.transaction()?;
    if tx.execute(
        "DELETE FROM web_tickets WHERE code=? AND login=? AND device=? AND expires>?",
        params![hash(code), login, device, now()],
    )? != 1
    {
        return Err(denied());
    }
    let expires: i64 = tx.query_row(
        "SELECT s.expires FROM sessions s JOIN devices d ON d.owner=s.owner WHERE s.code=? AND s.expires>? AND d.id=? AND d.approved=1 AND d.kind='host'",
        params![login, now(), device], |r| r.get(0),
    ).optional()?.ok_or_else(denied)?;
    let previous = cookie(headers, &name).map(hash);
    let existing: Option<String> = tx
        .query_row(
            "SELECT handle FROM web_sessions WHERE device=? AND login=? AND code=?",
            params![device, login, previous],
            |r| r.get(0),
        )
        .optional()?;
    let resumed = existing.is_some();
    let handle = if let Some(handle) = existing {
        tx.execute(
            "UPDATE web_sessions SET code=? WHERE handle=?",
            params![hash(&token), handle],
        )?;
        handle
    } else {
        let handle = secret()?;
        tx.execute(
            "INSERT INTO web_sessions(handle,code,device,login) VALUES(?,?,?,?)",
            params![handle, hash(&token), device, login],
        )?;
        handle
    };
    tx.execute(
        "INSERT OR IGNORE INTO web_static_grants(code,handle) VALUES(?,?)",
        params![hash(&static_token(&handle)), handle],
    )?;
    tx.commit()?;
    let remaining = (expires - now()).max(0);
    Ok((
        [(
            SET_COOKIE,
            format!(
                "{name}={token}; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age={remaining}"
            ),
        )],
        Json(json!({"ok":true,"resumed":resumed,"view":bookmark(&handle)})),
    )
        .into_response())
}

pub(super) fn bookmark(handle: &str) -> String {
    URL_SAFE_NO_PAD.encode(hash(&format!("astrion-web-bookmark-v1\n{handle}")))
}
fn static_token(handle: &str) -> String {
    URL_SAFE_NO_PAD.encode(hash(&format!("astrion-static-files-v1\n{handle}")))
}
pub(super) fn assets_path(device: &str, handle: &str) -> String {
    format!("/d/{device}/.astrion/assets/{}/", static_token(handle))
}

pub(super) fn authorized(app: &App, device: &str, headers: &HeaderMap) -> Result<String> {
    let token = cookie(headers, &cookie_name(device)).ok_or_else(denied)?;
    app.reg.db()?.query_row(
        "SELECT w.handle FROM web_sessions w JOIN sessions s ON s.code=w.login JOIN devices d ON d.id=w.device
         WHERE w.device=? AND w.code=? AND w.login=? AND d.approved=1 AND d.owner=s.owner AND s.expires>?",
        params![device, hash(token), login(headers)?, now()], |r| r.get(0),
    ).optional()?.ok_or_else(denied)
}

pub(super) fn static_handle(app: &App, device: &str, token: &str) -> Result<String> {
    if token.len() != 43 {
        return Err(denied());
    }
    app.reg
        .db()?
        .query_row(
            "SELECT w.handle FROM web_static_grants g JOIN web_sessions w ON w.handle=g.handle
         JOIN sessions s ON s.code=w.login JOIN devices d ON d.id=w.device
         WHERE g.code=? AND w.device=? AND d.approved=1 AND d.owner=s.owner AND s.expires>?",
            params![hash(token), device, now()],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(denied)
}

pub(super) fn active(app: &App, device: &str, handle: &str) -> Result<bool> {
    Ok(app.reg.db()?.query_row(
        "SELECT EXISTS(SELECT 1 FROM web_sessions w JOIN sessions s ON s.code=w.login JOIN devices d ON d.id=w.device
         WHERE w.handle=? AND d.id=? AND d.owner=s.owner AND d.approved=1 AND s.expires>?)",
        params![handle, device, now()], |r| r.get(0),
    )?)
}

/// Renew only cookies presented by a currently authenticated browser. Device heartbeats
/// and static capability URLs cannot keep an absent user's login alive.
pub(super) fn renew(app: &App, headers: &HeaderMap, response: &mut Response) -> Result<()> {
    let token = cookie(headers, "__Host-astrion_relay").ok_or_else(denied)?;
    // A login, logout or rotation response owns its new cookie values.
    if response.headers().get_all(SET_COOKIE).iter().any(|value| value.to_str().is_ok_and(|v| v.starts_with("__Host-astrion_relay="))) {
        return Ok(());
    }
    app.reg.user(headers)?;
    let lifetime = crate::store::SESSION_IDLE_SECONDS;
    let value = format!("__Host-astrion_relay={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={lifetime}");
    response.headers_mut().append(SET_COOKIE, value.parse().map_err(|_| invalid())?);
    let db = app.reg.db()?;
    let mut query = db.prepare("SELECT w.device FROM web_sessions w JOIN devices d ON d.id=w.device WHERE w.login=? AND d.approved=1")?;
    let devices = query.query_map([hash(token)], |row| row.get::<_,String>(0))?;
    for device in devices {
        let name = cookie_name(&device?);
        let Some(value) = cookie(headers, &name) else { continue; };
        let valid:bool = db.query_row("SELECT EXISTS(SELECT 1 FROM web_sessions WHERE device=? AND login=? AND code=?)",
            params![name.trim_start_matches("__Host-astrion_web_"),hash(token),hash(value)], |r|r.get(0))?;
        if valid && !response.headers().get_all(SET_COOKIE).iter().any(|v| v.to_str().is_ok_and(|v|v.starts_with(&format!("{name}=")))) {
            response.headers_mut().append(SET_COOKIE,
                format!("{name}={value}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={lifetime}").parse().map_err(|_|invalid())?);
        }
    }
    Ok(())
}
