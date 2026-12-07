use super::*;

const VIEW_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'";

pub(super) fn viewer() -> Response {
    (
        [(CONTENT_SECURITY_POLICY, VIEW_POLICY)],
        Html(include_str!("../../site/view.html")),
    )
        .into_response()
}
pub(super) fn open() -> Response {
    (
        [(CONTENT_SECURITY_POLICY, VIEW_POLICY)],
        Html(include_str!("../../site/open.html")),
    )
        .into_response()
}
pub(super) fn frame(origin: &str) -> Result<Response> {
    // An opaque frame can load the device's executable assets but cannot make
    // credentialed calls to the Relay. Its private Host requests use a MessagePort.
    let policy = format!(
        "sandbox allow-scripts allow-forms allow-downloads; default-src 'none'; script-src 'unsafe-inline' {origin}/assets/frame.js {origin}/d/; style-src 'unsafe-inline' {origin}/d/; img-src data: blob: https:; font-src data: {origin}/d/; media-src data: blob: https:; connect-src {origin}/d/ blob: data:; frame-src 'self' blob:; frame-ancestors 'self'; base-uri 'none'; form-action 'none'; object-src 'none'"
    );
    Ok((
        [(CONTENT_SECURITY_POLICY, policy)],
        Html(include_str!("../../site/frame.html")),
    )
        .into_response())
}

pub(super) fn public_asset(path: &str, method: &Method) -> Option<Response> {
    if method != Method::GET && method != Method::HEAD {
        return None;
    }
    let (mime, content) = match path {
        "/assets/open.js" => ("text/javascript", include_str!("../../site/open.js")),
        "/assets/navigation.js" => ("text/javascript", include_str!("../../site/navigation.js")),
        "/assets/view.js" => ("text/javascript", include_str!("../../site/view.js")),
        "/assets/frame.js" => ("text/javascript", include_str!("../../site/frame.js")),
        "/assets/view.css" => ("text/css", include_str!("../../site/view.css")),
        _ => return None,
    };
    Some(
        (
            [(CONTENT_TYPE, mime), (ACCESS_CONTROL_ALLOW_ORIGIN, "*")],
            content,
        )
            .into_response(),
    )
}

pub(super) async fn asset(
    app: &App,
    device: &str,
    route: &str,
    mut req: Request<Body>,
) -> Result<Response> {
    let (token, file) = route.split_once('/').ok_or_else(invalid)?;
    if !matches!(*req.method(), Method::GET | Method::HEAD)
        || file.len() > 4096
        || !file
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-/@+".contains(&b))
        || file
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
        || matches!(
            header(req.headers(), "sec-fetch-dest"),
            Some(
                "document"
                    | "iframe"
                    | "frame"
                    | "object"
                    | "embed"
                    | "serviceworker"
                    | "sharedworker"
                    | "worker"
            )
        )
        || req.headers().contains_key("service-worker")
    {
        return Err(denied());
    }
    let handle = session::static_handle(app, device, token)?;
    let path = format!("/static/{file}");
    // Text assets can change length when their root-relative static imports are mounted.
    req.headers_mut().remove(RANGE);
    req.headers_mut().remove(IF_NONE_MATCH);
    let reply = exchange(app, device, &handle, path, req).await?;
    if reply.status != 200 {
        return Ok(StatusCode::from_u16(reply.status)
            .map_err(|_| invalid())?
            .into_response());
    }
    let mime = reply
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.split(';').next().unwrap_or("").trim())
        .ok_or_else(invalid)?;
    let data = body_bytes(&reply)?;
    let body = match mime {
        "application/javascript" | "text/javascript" | "text/css" => {
            let text = std::str::from_utf8(&data).map_err(|_| invalid())?;
            // Vite chunks import each other relatively. The Host also ships literal
            // root-relative URLs in CSS url(), JavaScript strings and templates.
            let root = session::assets_path(device, &handle);
            let mut text = text.to_owned();
            for delimiter in ["\"", "'", "`", "("] {
                text = text.replace(
                    &format!("{delimiter}/static/"),
                    &format!("{delimiter}{root}"),
                );
            }
            Body::from(text)
        }
        t if t.starts_with("image/")
            || t.starts_with("font/")
            || t.starts_with("audio/")
            || t.starts_with("video/")
            || matches!(
                t,
                "application/font-woff"
                    | "application/octet-stream"
                    | "application/json"
                    | "application/wasm"
            ) =>
        {
            Body::from(data)
        }
        _ => return Err(denied()),
    };
    Ok((
        [
            (CONTENT_TYPE, mime),
            (ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (X_FRAME_OPTIONS, "DENY"),
        ],
        body,
    )
        .into_response())
}
