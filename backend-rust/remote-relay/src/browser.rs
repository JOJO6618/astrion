use crate::{Error, Result, denied, device::authenticated, hash, invalid, now, secret, web::App};
use astrion_remote_device::browser::{
    BrowserReply, BrowserRequest, MAX_BODY, MAX_ENVELOPE, request_header, valid_path,
};
use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{Path, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header::*},
    middleware::Next,
    response::{Html, IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};

mod pages;
mod session;
pub(crate) use session::{setup, ticket};

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn trusted_request(app: &App, req: &Request<Body>, require_marker: bool) -> Result<()> {
    let headers = req.headers();
    let origin = header(headers, "origin");
    if origin.is_some_and(|s| s != app.origin)
        || (req.method() != Method::GET
            && req.method() != Method::HEAD
            && origin != Some(&app.origin))
        || header(headers, "sec-fetch-site").is_some_and(|s| !matches!(s, "same-origin" | "none"))
        || (require_marker && header(headers, "x-astrion-view") != Some("1"))
        || header(headers, "referer").is_some_and(|s| {
            url::Url::parse(s).map_or(true, |u| u.origin().ascii_serialization() != app.origin)
        })
    {
        return Err(denied());
    }
    Ok(())
}

pub(crate) async fn dispatch(State(app): State<App>, req: Request<Body>, next: Next) -> Response {
    let host = header(req.headers(), "host").or_else(|| req.uri().authority().map(|a| a.as_str()));
    if host.is_none_or(|h| !h.eq_ignore_ascii_case(&app.authority)) {
        return denied().into_response();
    }
    let path = req.uri().path();
    let renewal = (!path.starts_with("/device/") && !path.starts_with("/assets/")
        && !path.contains("/.astrion/assets/") && trusted_request(&app, &req, false).is_ok())
        .then(|| req.headers().clone());
    let result = if let Some(rest) = path.strip_prefix("/d/") {
        let (id, route) = rest.split_once('/').unwrap_or((rest, ""));
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            Err(invalid())
        } else if !rest.contains('/') && req.method() == Method::GET {
            Ok((
                StatusCode::TEMPORARY_REDIRECT,
                [(LOCATION, format!("/d/{id}/"))],
            )
                .into_response())
        } else {
            serve(&app, &id.to_owned(), &route.to_owned(), req).await
        }
    } else if req.method() == Method::GET
        && matches!(
            header(req.headers(), "sec-fetch-dest"),
            Some("iframe" | "frame")
        )
    {
        // The sandbox retains the Host's real logical URL across full navigations. This
        // bootstrap contains only Relay code and carries no device or account authority.
        pages::frame(&app.origin)
    } else if let Some(response) = pages::public_asset(path, req.method()) {
        Ok(response)
    } else {
        let mut response = next.run(req).await;
        if let Some(headers) = &renewal { let _ = session::renew(&app, headers, &mut response); }
        return response;
    };
    let mut response = result.unwrap_or_else(IntoResponse::into_response);
    if let Some(headers) = &renewal { let _ = session::renew(&app, headers, &mut response); }
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(VARY, HeaderValue::from_static("Sec-Fetch-Dest"));
    headers
        .entry(CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(
            "sandbox; default-src 'none'; frame-ancestors 'none'",
        ));
    response
}

#[derive(Deserialize)]
struct Ticket {
    code: String,
}

async fn serve(app: &App, id: &str, route: &str, req: Request<Body>) -> Result<Response> {
    if let Some(rest) = route.strip_prefix(".astrion/assets/") {
        return pages::asset(app, id, rest, req).await;
    }
    match (req.method(), route) {
        (&Method::GET, ".astrion/open") => Ok(pages::open()),
        (&Method::POST, ".astrion/claim") => {
            trusted_request(app, &req, false)?;
            let (parts, body) = req.into_parts();
            let bytes = to_bytes(body, 1024).await.map_err(|_| invalid())?;
            let ticket: Ticket = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            session::claim(app, id, &ticket.code, &parts.headers)
        }
        (&Method::GET, ".astrion/context") => {
            trusted_request(app, &req, true)?;
            let handle = session::authorized(app, id, req.headers())?;
            Ok(Json(json!({"view":session::bookmark(&handle), "assets":session::assets_path(id,&handle)})).into_response())
        }
        (_, ".astrion/http") => {
            trusted_request(app, &req, true)?;
            let handle = session::authorized(app, id, req.headers())?;
            if header(req.headers(), "x-astrion-window") != Some(&session::bookmark(&handle)) {
                return Err(denied());
            }
            let query = req.uri().query().ok_or_else(invalid)?;
            let mut params = url::form_urlencoded::parse(query.as_bytes());
            let (key, path) = params.next().ok_or_else(invalid)?;
            if key != "path" || params.next().is_some() {
                return Err(invalid());
            }
            private_http(app, id, &handle, path.into_owned(), req).await
        }
        (_, rest) if rest.starts_with(".astrion/") => Err(invalid()),
        (&Method::GET, _) => Ok(pages::viewer()),
        _ => Err(invalid()),
    }
}

async fn exchange(
    app: &App,
    id: &str,
    handle: &str,
    path: String,
    req: Request<Body>,
) -> Result<BrowserReply> {
    if !valid_path(&path)
        || !matches!(
            *req.method(),
            Method::GET
                | Method::HEAD
                | Method::POST
                | Method::DELETE
                | Method::PUT
                | Method::PATCH
                | Method::OPTIONS
        )
    {
        return Err(invalid());
    }
    let (parts, body) = req.into_parts();
    let headers = parts
        .headers
        .iter()
        .filter(|(k, _)| request_header(k.as_str()))
        .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_owned())))
        .collect();
    let bytes = to_bytes(body, MAX_BODY)
        .await
        .map_err(|_| Error(StatusCode::PAYLOAD_TOO_LARGE, "Request too large"))?;
    let job = BrowserRequest {
        id: String::new(),
        session: handle.to_owned(),
        method: parts.method.to_string(),
        path,
        headers,
        body: URL_SAFE_NO_PAD.encode(bytes),
    };
    let reply = app.broker.send(id, job).await?;
    if !session::active(app, id, handle)? {
        return Err(denied());
    }
    Ok(reply)
}

fn body_bytes(reply: &BrowserReply) -> Result<Vec<u8>> {
    let bytes = URL_SAFE_NO_PAD.decode(&reply.body).map_err(|_| invalid())?;
    if bytes.len() > MAX_BODY {
        return Err(invalid());
    }
    Ok(bytes)
}

async fn private_http(
    app: &App,
    id: &str,
    handle: &str,
    path: String,
    req: Request<Body>,
) -> Result<Response> {
    let logout = path.split('?').next() == Some("/logout")
        && matches!(*req.method(), Method::GET | Method::POST);
    let reply = exchange(app, id, handle, path, req).await?;
    let status = StatusCode::from_u16(reply.status).map_err(|_| invalid())?;
    if logout && (200..400).contains(&reply.status) {
        app.reg
            .db()?
            .execute("DELETE FROM web_sessions WHERE handle=?", [handle])?;
        return Ok((
            [(
                SET_COOKIE,
                format!(
                    "{}=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0",
                    session::cookie_name(id)
                ),
            )],
            [("x-astrion-exit", "1")],
            Json(json!({"success":true})),
        )
            .into_response());
    }
    let mut response = Response::new(Body::from(body_bytes(&reply)?));
    *response.status_mut() = if status.is_redirection() && status != StatusCode::NOT_MODIFIED {
        StatusCode::OK
    } else {
        status
    };
    let headers = response.headers_mut();
    headers.insert("x-astrion-host-status", HeaderValue::from(reply.status));
    for (name, value) in reply.headers {
        let key = match name.as_str() {
            "location" if valid_path(&value) => HeaderName::from_static("x-astrion-host-location"),
            "x-astrion-application-page" if value == "1" => {
                HeaderName::from_static("x-astrion-application-page")
            }
            "content-type"
            | "content-disposition"
            | "content-range"
            | "content-encoding"
            | "accept-ranges"
            | "etag"
            | "retry-after" => HeaderName::from_bytes(name.as_bytes()).map_err(|_| invalid())?,
            _ => continue,
        };
        headers.insert(key, HeaderValue::from_str(&value).map_err(|_| invalid())?);
    }
    Ok(response)
}

pub(crate) async fn pull(State(app): State<App>, headers: HeaderMap) -> Result<Json<Value>> {
    let id = authenticated(&app, &headers)?;
    let job = app
        .broker
        .take(&id, |handle| {
            session::active(&app, &id, handle).unwrap_or(false)
        })
        .await?;
    Ok(Json(json!({"request":job})))
}

pub(crate) async fn done(
    State(app): State<App>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<Value>> {
    let id = authenticated(&app, &headers)?;
    let bytes = to_bytes(body, MAX_ENVELOPE).await.map_err(|_| invalid())?;
    let reply: BrowserReply = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    app.broker.resolve(&id, reply)?;
    Ok(Json(json!({"ok":true})))
}
