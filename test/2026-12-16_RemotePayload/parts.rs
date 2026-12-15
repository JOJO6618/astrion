use super::*;
use crate::web_auth::WebAuthConfig;
use axum::routing::get;
use serde_json::Value;
use std::io::Read;

fn job(path: &str) -> BrowserRequest {
    BrowserRequest {
        id: Uuid::new_v4().to_string(),
        session: "a".repeat(43),
        method: "GET".into(),
        path: path.into(),
        headers: vec![("x-requested-with".into(), "Astrion-Parts-1".into())],
        body: String::new(),
    }
}

fn body(reply: &BrowserReply) -> Vec<u8> {
    let data = URL_SAFE_NO_PAD.decode(&reply.body).unwrap();
    assert!(data.len() <= MAX_BODY);
    if reply
        .headers
        .iter()
        .any(|(k, v)| k == "content-encoding" && v == "gzip")
    {
        let mut raw = vec![];
        flate2::read::GzDecoder::new(data.as_slice())
            .read_to_end(&mut raw)
            .unwrap();
        raw
    } else {
        data
    }
}
fn json(reply: &BrowserReply) -> Value {
    serde_json::from_slice(&body(reply)).unwrap()
}

#[tokio::test]
async fn remote_payload_authenticated_roundtrip() {
    let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
    std::fs::create_dir(&root).unwrap();
    let auth = WebAuth::new(WebAuthConfig::new(&root, 18185)).unwrap();
    let content = Bytes::from(format!(
        "{{\"history\":\"{}终\"}}",
        "测".repeat(MAX_BODY / 3)
    ));
    let payload = content.clone();
    let api = Router::new().route(
        "/api/test",
        get(move || async move { ([("content-type", "application/json")], payload) }),
    );
    let browsers = RemoteBrowsers::new(auth.clone(), auth.router().merge(auth.protect_api(api)));
    let csrf = browsers.serve(job("/api/csrf-token")).await.unwrap();
    let mut login = job("/host-login");
    login.method = "POST".into();
    login.headers.push((
        "x-csrf-token".into(),
        json(&csrf)["token"].as_str().unwrap().into(),
    ));
    assert_eq!(browsers.serve(login).await.unwrap().status, 200);
    let mut legacy = job("/api/test");
    legacy.headers.clear();
    let rejected = browsers.serve(legacy).await.unwrap();
    assert_eq!(rejected.status, 413);
    assert_eq!(json(&rejected)["code"], "remote_response_too_large");
    let manifest = browsers.serve(job("/api/test")).await.unwrap();
    assert_eq!(manifest.status, 200);
    let info = json(&manifest);
    assert_eq!(info["size"], content.len());
    let path = format!("{PREFIX}{}/", info["key"].as_str().unwrap());
    let mut wrong = job(&format!("{path}0"));
    wrong.session = "b".repeat(43);
    assert_eq!(browsers.serve(wrong).await.unwrap().status, 401);
    assert_eq!(
        browsers
            .serve(job(&format!("{path}1")))
            .await
            .unwrap()
            .status,
        410
    );
    let mut received = Vec::new();
    for offset in (0..content.len()).step_by(PART) {
        let reply = browsers
            .serve(job(&format!("{path}{offset}")))
            .await
            .unwrap();
        assert_eq!(reply.status, 200);
        if offset == 0 {
            assert!(reply.body.len() < PART / 10);
        }
        received.extend(body(&reply));
    }
    assert!(received.as_slice() == &content[..]);
    assert!(browsers.parts.0.lock().unwrap().is_empty());
    assert_eq!(
        browsers
            .serve(job(&format!("{path}0")))
            .await
            .unwrap()
            .status,
        410
    );
    assert_eq!(
        json(&failed_reply("id".into()))["code"],
        "remote_host_error"
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn remote_payload_owner_expiry_cancel() {
    let parts = Parts::default();
    let cookie = HeaderValue::from_static("test");
    let open = || {
        let reply = parts
            .start(
                "id".into(),
                "s".into(),
                cookie.clone(),
                Bytes::from_static(b"body"),
                "application/json",
            )
            .unwrap();
        format!("{PREFIX}{}/", json(&reply)["key"].as_str().unwrap())
    };
    let path = open();
    assert!(parts.take(&format!("{path}0"), "other", &cookie).is_none());
    assert!(
        parts
            .take(
                &format!("{path}0"),
                "s",
                &HeaderValue::from_static("rotated")
            )
            .is_none()
    );
    assert!(parts.take(&format!("{path}cancel"), "s", &cookie).is_some());
    assert!(parts.0.lock().unwrap().is_empty());
    let path = open();
    parts.0.lock().unwrap().values_mut().next().unwrap().touched -= IDLE;
    assert!(parts.take(&format!("{path}0"), "s", &cookie).is_none());
}
