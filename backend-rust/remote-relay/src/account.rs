use crate::{Error, Result, denied, internal, invalid, secret, unauthorized, web::App};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header::SET_COOKIE},
    response::{IntoResponse, Response},
};
use scrypt::{
    Scrypt,
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;
use webauthn_rs::prelude::*;

pub(crate) enum Ceremony {
    Register {
        id: Uuid,
        name: String,
        invite: String,
        state: PasskeyRegistration,
    },
    Login {
        id: String,
        key: String,
        state: PasskeyAuthentication,
    },
}

#[derive(Default)]
pub(crate) struct Attempts {
    attempts: Mutex<HashMap<String, (Instant, u32)>>,
}
impl Attempts {
    pub fn take(&self, key: &str, limit: u32) -> Result<()> {
        let mut entries = self.attempts.lock().map_err(|_| internal())?;
        entries.retain(|_, entry| entry.0.elapsed() < Duration::from_secs(60));
        let limited = || Error(StatusCode::TOO_MANY_REQUESTS, "Try again later");
        if entries.len() >= 2048 && !entries.contains_key(key) {
            return Err(limited());
        }
        let entry = entries.entry(key.into()).or_insert((Instant::now(), 0));
        if entry.1 >= limit {
            return Err(limited());
        }
        entry.1 += 1;
        Ok(())
    }
}
#[derive(Deserialize)]
pub(crate) struct Start {
    name: String,
    invite: Option<String>,
    password: Option<String>,
}
#[derive(Deserialize)]
pub(crate) struct Finish {
    flow: String,
    credential: Value,
}

fn name(value: &str) -> Result<String> {
    let value = value.trim().to_ascii_lowercase();
    if (1..=80).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'@'))
    {
        Ok(value)
    } else {
        Err(invalid())
    }
}
fn login_response(app: &App, id: &str) -> Result<Response> {
    let session = app.reg.session(id)?;
    let lifetime = crate::store::SESSION_IDLE_SECONDS;
    Ok(([(SET_COOKIE,format!("__Host-astrion_relay={session}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={lifetime}"))], Json(json!({"ok":true}))).into_response())
}
pub(crate) async fn password(State(app): State<App>, Json(body): Json<Start>) -> Result<Response> {
    let username = name(&body.name)?;
    let password = body.password.ok_or_else(invalid)?;
    if !(8..=1024).contains(&password.len()) {
        return Err(invalid());
    }
    app.attempts.take("password/global", 100)?;
    app.attempts.take(&format!("account/{username}"), 10)?;
    let permit = app
        .work
        .clone()
        .try_acquire_owned()
        .map_err(|_| Error(StatusCode::TOO_MANY_REQUESTS, "Try again later"))?;
    let id = if let Some(invite) = body.invite {
        app.reg.available_name(&username, &invite)?;
        let raw = secret()?;
        let encoded = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let salt = SaltString::encode_b64(&raw.as_bytes()[..24]).map_err(|_| internal())?;
            Scrypt
                .hash_password(password.as_bytes(), &salt)
                .map(|p| p.to_string())
                .map_err(|_| internal())
        })
        .await
        .map_err(|_| internal())??;
        let id = Uuid::new_v4().to_string();
        app.reg
            .register(&id, &username, &invite, Some(&encoded), None)?;
        id
    } else {
        let credentials = app.reg.credentials(&username)?;
        let encoded = credentials.as_ref().and_then(|c| c.1.clone());
        let accepted = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            if let Some(stored) = encoded {
                let stored = PasswordHash::new(&stored).map_err(|_| internal())?;
                Ok::<_, Error>(Scrypt.verify_password(password.as_bytes(), &stored).is_ok())
            } else {
                let salt =
                    SaltString::encode_b64(b"astrion-relay-dummy-hash").map_err(|_| internal())?;
                let _ = Scrypt.hash_password(password.as_bytes(), &salt);
                Ok(false)
            }
        })
        .await
        .map_err(|_| internal())??;
        if !accepted {
            return Err(unauthorized());
        }
        credentials.ok_or_else(unauthorized)?.0
    };
    login_response(&app, &id)
}
pub(crate) async fn begin(State(app): State<App>, Json(body): Json<Start>) -> Result<Json<Value>> {
    app.attempts.take("passkey/global", 180)?;
    let username = name(&body.name)?;
    let (options, ceremony) = if let Some(invite) = body.invite {
        app.reg.available_name(&username, &invite)?;
        let id = Uuid::new_v4();
        let (options, state) = app
            .webauthn
            .start_passkey_registration(id, &username, &username, None)
            .map_err(|_| invalid())?;
        (
            json!(options),
            Ceremony::Register {
                id,
                name: username,
                invite,
                state,
            },
        )
    } else {
        let (id, _, stored) = app.reg.credentials(&username)?.ok_or_else(unauthorized)?;
        let key = stored.ok_or_else(unauthorized)?;
        let passkey = serde_json::from_str(&key).map_err(|_| internal())?;
        let (options, state) = app
            .webauthn
            .start_passkey_authentication(&[passkey])
            .map_err(|_| denied())?;
        (json!(options), Ceremony::Login { id, key, state })
    };
    let flow = secret()?;
    let mut flows = app.flows.lock().map_err(|_| internal())?;
    flows.retain(|_, (start, _)| start.elapsed() < Duration::from_secs(180));
    if flows.len() >= 512 {
        return Err(Error(StatusCode::TOO_MANY_REQUESTS, "Try again later"));
    }
    flows.insert(flow.clone(), (Instant::now(), ceremony));
    Ok(Json(json!({"flow":flow,"options":options})))
}
pub(crate) async fn finish(State(app): State<App>, Json(body): Json<Finish>) -> Result<Response> {
    let (start, flow) = app
        .flows
        .lock()
        .map_err(|_| internal())?
        .remove(&body.flow)
        .ok_or_else(denied)?;
    if start.elapsed() >= Duration::from_secs(180) {
        return Err(denied());
    }
    let id = match flow {
        Ceremony::Register {
            id,
            name,
            invite,
            state,
        } => {
            let credential = serde_json::from_value(body.credential).map_err(|_| invalid())?;
            let key = app
                .webauthn
                .finish_passkey_registration(&credential, &state)
                .map_err(|_| denied())?;
            let encoded = serde_json::to_string(&key).map_err(|_| internal())?;
            app.reg
                .register(&id.to_string(), &name, &invite, None, Some(&encoded))?;
            id.to_string()
        }
        Ceremony::Login { id, key, state } => {
            let credential = serde_json::from_value(body.credential).map_err(|_| invalid())?;
            let result = app
                .webauthn
                .finish_passkey_authentication(&credential, &state)
                .map_err(|_| denied())?;
            let mut credential: Passkey = serde_json::from_str(&key).map_err(|_| internal())?;
            credential.update_credential(&result).ok_or_else(denied)?;
            let updated = serde_json::to_string(&credential).map_err(|_| internal())?;
            if app.reg.db()?.execute(
                "UPDATE accounts SET passkey=? WHERE id=? AND passkey=?",
                rusqlite::params![updated, id, key],
            )? != 1
            {
                return Err(denied());
            }
            id
        }
    };
    login_response(&app, &id)
}
pub(crate) async fn logout(State(app): State<App>, headers: HeaderMap) -> Result<Response> {
    app.reg.logout(&headers)?;
    Ok((
        [(
            SET_COOKIE,
            "__Host-astrion_relay=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Strict",
        )],
        Json(json!({"ok":true})),
    )
        .into_response())
}
