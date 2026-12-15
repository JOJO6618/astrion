//! Browser requests from this Host's explicitly enrolled Relay. The Relay gets
//! the HTTP response, while the Host's own session cookie stays in this process.
mod parts;
use super::{WEB_SESSION_LIFETIME, WebAuth};

use astrion_remote_device::browser::{
    BrowserReply, BrowserRequest, MAX_BODY, request_header, response_header, valid_path,
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        HeaderName, HeaderValue, Method, Request,
        header::{COOKIE, HOST, ORIGIN, SET_COOKIE},
    },
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

pub(crate) fn failed_reply(id: String) -> BrowserReply {
    parts::error(
        id,
        502,
        "remote_host_error",
        "目标机无法处理此次网页请求，请重试。",
    )
}

/// Only an in-process request from the paired browser adapter carries this marker.
#[derive(Clone, Copy)]
pub(super) struct PairedBrowser;

type CookieJar = Arc<AsyncMutex<Option<HeaderValue>>>;

#[derive(Clone)]
pub(crate) struct RemoteBrowsers {
    jars: Arc<Mutex<HashMap<String, (Instant, CookieJar)>>>,
    auth: WebAuth,
    router: Router,
    parts: parts::Parts,
}

impl RemoteBrowsers {
    pub(crate) fn new(auth: WebAuth, router: Router) -> Self {
        Self {
            jars: Default::default(),
            parts: Default::default(),
            auth,
            router,
        }
    }

    fn jar(&self, handle: &str) -> io::Result<CookieJar> {
        if handle.len() != 43
            || !handle
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(io::Error::other("Invalid remote browser session"));
        }
        let mut jars = self
            .jars
            .lock()
            .map_err(|_| io::Error::other("Browser sessions unavailable"))?;
        jars.retain(|_, (last_used, _)| last_used.elapsed() < WEB_SESSION_LIFETIME);
        if let Some((last_used, jar)) = jars.get_mut(handle) {
            *last_used = Instant::now();
            return Ok(jar.clone());
        }
        if jars.len() >= 256 {
            return Err(io::Error::other("Remote browser session limit reached"));
        }
        let jar = CookieJar::default();
        jars.insert(handle.into(), (Instant::now(), jar.clone()));
        Ok(jar)
    }

    pub(crate) async fn serve(&self, job: BrowserRequest) -> io::Result<BrowserReply> {
        if !valid_path(&job.path) || job.headers.len() > 64 {
            return Err(io::Error::other("Invalid Host request"));
        }
        let method = Method::from_bytes(job.method.as_bytes()).map_err(io::Error::other)?;
        if !matches!(
            method,
            Method::GET
                | Method::HEAD
                | Method::POST
                | Method::PUT
                | Method::PATCH
                | Method::DELETE
                | Method::OPTIONS
        ) {
            return Err(io::Error::other("Unsupported Host method"));
        }
        let data = URL_SAFE_NO_PAD.decode(job.body).map_err(io::Error::other)?;
        if data.len() > MAX_BODY {
            return Err(io::Error::other("Request too large"));
        }
        let config = &self.auth.0.config;
        let host = format!("127.0.0.1:{}", config.port);
        let scheme = if config.secure_cookie {
            "https"
        } else {
            "http"
        };
        let path = job.path.split('?').next().unwrap_or_default();
        // Serialize operations that issue, rotate or clear this browser's cookie.
        // Application requests only take the lock long enough to copy the cookie.
        let changes_cookie = matches!(
            path,
            "/api/csrf-token" | "/host-login" | "/logout" | "/api/host-password/disable"
        );
        let jar = self.jar(&job.session)?;
        let guard = jar.lock().await;
        let cookie = guard.clone();
        let mut request = Request::builder()
            .method(method)
            .uri(job.path)
            .header(HOST, &host)
            .header(ORIGIN, format!("{scheme}://{host}"))
            .extension(PairedBrowser);
        if let Some(cookie) = guard.as_ref() {
            request = request.header(COOKIE, cookie);
        }
        let mut rotation = changes_cookie.then_some(guard);
        for (key, value) in job.headers {
            if request_header(&key) {
                request = request.header(
                    HeaderName::from_bytes(key.as_bytes()).map_err(io::Error::other)?,
                    HeaderValue::from_str(&value).map_err(io::Error::other)?,
                );
            }
        }
        let request = request.body(Body::from(data)).map_err(io::Error::other)?;
        if request.uri().path().starts_with(parts::PREFIX) {
            return self
                .parts
                .read(&self.auth, job.id, &job.session, request)
                .await;
        }
        let negotiated = request.method() == Method::GET
            && request.uri().path().starts_with("/api/")
            && request
                .headers()
                .get("x-requested-with")
                .is_some_and(|v| v == "Astrion-Parts-1");
        let result = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("Router is infallible");
        if let Some(jar) = rotation.as_mut() {
            for header in result.headers().get_all(SET_COOKIE) {
                let Some(pair) = header.to_str().ok().and_then(|s| s.split(';').next()) else {
                    continue;
                };
                if let Some((name, value)) = pair.split_once('=')
                    && name == self.auth.0.cookie_name
                {
                    **jar = if value.is_empty() {
                        None
                    } else {
                        Some(HeaderValue::from_str(pair).map_err(io::Error::other)?)
                    };
                }
            }
        }
        drop(rotation);
        let status = result.status().as_u16();
        let mut headers: Vec<_> = result
            .headers()
            .iter()
            .filter(|(k, _)| response_header(k.as_str()))
            .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.into())))
            .collect();
        if result
            .extensions()
            .get::<crate::web_assets::ApplicationPage>()
            .is_some()
        {
            headers.push(("x-astrion-application-page".into(), "1".into()));
        }
        let mime = result
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        let chunkable = negotiated
            && status == 200
            && cookie.is_some()
            && !result.headers().contains_key("content-encoding")
            && !result.headers().contains_key("content-disposition")
            && mime == "application/json";
        let limit = if chunkable { parts::LIMIT } else { MAX_BODY };
        let bytes = match to_bytes(result.into_body(), limit).await {
            Ok(bytes) => bytes,
            Err(e)
                if std::error::Error::source(&e)
                    .is_some_and(|cause| cause.is::<http_body_util::LengthLimitError>()) =>
            {
                return Ok(parts::error(
                    job.id,
                    413,
                    "remote_response_too_large",
                    &format!(
                        "目标机响应超过远程传输上限（{} MiB）。",
                        limit / 1024 / 1024
                    ),
                ));
            }
            Err(e) => return Err(io::Error::other(e)),
        };
        if bytes.len() > MAX_BODY
            && let Some(cookie) = cookie
        {
            return self.parts.start(job.id, job.session, cookie, bytes, &mime);
        }
        parts::encode(job.id, status, headers, bytes, chunkable).await
    }
}
