use crate::{
    Registry, Result,
    account::{self, Attempts, Ceremony},
    denied, device, invalid, site,
};
use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, State},
    http::{
        Request,
        header::{
            CACHE_CONTROL, CONTENT_SECURITY_POLICY, HOST, ORIGIN, REFERRER_POLICY,
            X_CONTENT_TYPE_OPTIONS,
        },
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::sync::Semaphore;
use url::Url;
use webauthn_rs::prelude::{Webauthn, WebauthnBuilder};

#[derive(Clone)]
pub(crate) struct App {
    pub reg: Registry,
    pub origin: String,
    pub authority: String,
    pub webauthn: Arc<Webauthn>,
    pub flows: Arc<Mutex<HashMap<String, (Instant, Ceremony)>>>,
    pub attempts: Arc<Attempts>,
    pub work: Arc<Semaphore>,
    pub proofs: Arc<crate::workspace_proof::Pending>,
    pub broker: Arc<crate::broker::Broker>,
}
pub fn router(reg: Registry, origin: &str) -> Result<Router> {
    router_with_android(reg, origin, None)
}

pub fn router_with_android(
    reg: Registry,
    origin: &str,
    signing_cert: Option<&str>,
) -> Result<Router> {
    let android = signing_cert
        .map(crate::android::AndroidApp::from_fingerprint)
        .transpose()?;
    let url = Url::parse(origin).map_err(|_| invalid())?;
    if url.scheme() != "https"
        || url.path() != "/"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid());
    }
    let origin = url.origin().ascii_serialization();
    let authority = origin.trim_start_matches("https://").to_owned();
    let mut builder = WebauthnBuilder::new(url.host_str().ok_or_else(invalid)?, &url)
        .map_err(|_| invalid())?
        .rp_name("Astrion Remote");
    if let Some(app) = &android {
        builder = builder.append_allowed_origin(&app.origin()?);
    }
    let auth = builder.build().map_err(|_| invalid())?;
    let statements: Vec<_> = android.iter().map(|app| app.statement()).collect();
    crate::browser::setup(&reg)?;
    let state = App {
        reg,
        origin,
        authority,
        webauthn: Arc::new(auth),
        flows: Default::default(),
        attempts: Default::default(),
        work: Arc::new(Semaphore::new(2)),
        broker: Default::default(),
        proofs: Default::default(),
    };
    let routes = Router::new()
        .route("/api/devices/{id}/open", post(crate::browser::ticket))
        .route("/device/web/pull", post(crate::browser::pull))
        .route("/device/web/done", post(crate::browser::done))
        .route("/", get(site::index))
        .route("/assets/relay.js", get(site::script))
        .route("/assets/relay.css", get(site::style))
        .route(
            "/.well-known/assetlinks.json",
            get(move || async move { Json(statements) }),
        )
        .route(
            "/.well-known/astrion-remote",
            get(|| async {
                Json(serde_json::json!({"product":"astrion","protocol":1,"role":"relay"}))
            }),
        )
        .route("/api/account/password", post(account::password))
        .route("/api/account/passkey/begin", post(account::begin))
        .route("/api/account/passkey/finish", post(account::finish))
        .route("/api/account/logout", post(account::logout))
        .route("/api/me", get(device::me))
        .route("/api/invites", post(device::invite))
        .route("/api/enrollments", post(device::enrollment))
        .route("/api/devices/{id}/approve", post(device::approve))
        .route("/api/devices/{id}/revoke", post(device::revoke))
        .route("/device/enroll", post(device::enroll))
        .route("/device/challenge", post(device::challenge))
        .route("/device/prove", post(device::prove))
        .route("/device/heartbeat", post(crate::directory::publish))
        .route("/device/workspace/verify", post(crate::workspace_proof::request))
        .route("/device/workspace/proof", post(crate::workspace_proof::reply).layer(DefaultBodyLimit::max(1024*1024)))
        .route("/device/directory", post(crate::directory::list))
        .layer(DefaultBodyLimit::max(128 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), guard));
    Ok(Router::new()
        .fallback_service(routes.with_state(state.clone()))
        .layer(middleware::from_fn_with_state(
            state,
            crate::browser::dispatch,
        )))
}
async fn guard(State(app): State<App>, req: Request<Body>, next: Next) -> Response {
    let authority = req
        .headers()
        .get(HOST)
        .and_then(|h| h.to_str().ok())
        .or_else(|| req.uri().authority().map(|a| a.as_str()));
    let endpoint = req.uri().path();
    let browser_mutation =
        req.method() == axum::http::Method::POST && endpoint.starts_with("/api/");
    let mut response = if authority != Some(app.authority.as_str())
        || (browser_mutation
            && req.headers().get(ORIGIN).and_then(|h| h.to_str().ok()) != Some(app.origin.as_str()))
    {
        denied().into_response()
    } else {
        next.run(req).await
    };
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, "no-store".parse().unwrap());
    headers.insert(X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(REFERRER_POLICY, "no-referrer".parse().unwrap());
    headers.insert(CONTENT_SECURITY_POLICY,"default-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'".parse().unwrap());
    response
}
