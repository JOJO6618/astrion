use super::*;
use crate::providers::{ProviderConfig, codex_router};
use crate::web_auth::BrowserSession;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request},
};
use std::path::PathBuf;
use tower::ServiceExt;

struct Data(PathBuf);
impl Data {
    fn new() -> Self {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test/2026-12-14_Codex代理与连接")
            .join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn proxy_migration_runs_before_first_login_and_only_once() {
    let fresh = Data::new();
    migrate(&fresh.0, || {
        panic!("new install should not inspect system proxy")
    })
    .unwrap();
    assert_eq!(read(&fresh.0).unwrap()["proxy_enabled"], false);
    for found in [true, false] {
        let old = Data::new();
        fs::write(old.0.join("host_api_token"), b"fixture").unwrap();
        migrate(&old.0, || {
            if found {
                net::manual_proxy("localhost:7897")
            } else {
                None
            }
        })
        .unwrap();
        let mut s = read(&old.0).unwrap();
        assert_eq!(s["proxy_enabled"], found);
        assert!(s.get("proxy").is_none());
        s["proxy_enabled"] = json!(false);
        write_private_json_blocking(&old.0.join(FILE), &s).unwrap();
        migrate(&old.0, || panic!("manual off is final")).unwrap();
        assert_eq!(read(&old.0).unwrap(), s);
    }
}

#[test]
fn proxy_invalid_cache_is_not_overwritten() {
    let old = Data::new();
    fs::write(old.0.join(FILE), b"{").unwrap();
    assert!(initialize_codex_network(&old.0).is_err());
    assert_eq!(fs::read(old.0.join(FILE)).unwrap(), b"{");
}

async fn api(router: &Router, patch: Option<Value>) -> (StatusCode, Value) {
    let method = if patch.is_some() {
        Method::POST
    } else {
        Method::GET
    };
    let mut request = Request::builder()
        .method(method)
        .uri("/api/codex/settings")
        .header("content-type", "application/json")
        .body(Body::from(patch.map(|v| v.to_string()).unwrap_or_default()))
        .unwrap();
    request.extensions_mut().insert(BrowserSession::synthetic());
    let response = router.clone().oneshot(request).await.unwrap();
    (
        response.status(),
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap(),
    )
}

#[tokio::test]
async fn proxy_http_preserves_manual_address_and_legacy_cache() {
    let d = Data::new();
    let value =
        json!({"models":[1],"client_version":"1.2.3","proxy":"http://user:secret@localhost:7897"});
    write_private_json_blocking(&d.0.join(FILE), &value).unwrap();
    migrate(&d.0, || panic!("manual wins")).unwrap();
    let router = codex_router(ProviderConfig::new(&d.0, &d.0, &d.0).without_modelsdev_refresh());
    let (status, body) = api(&router, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["proxy_source"], "configured");
    assert_eq!(body["effective_proxy"], "http://localhost:7897");
    let (_, off) = api(&router, Some(json!({"proxy_enabled":false}))).await;
    assert_eq!(off["proxy"], value["proxy"]);
    assert!(off["effective_proxy"].is_null());
    assert!(effective_proxy(&read(&d.0).unwrap()).unwrap().is_none());
    for invalid in [
        json!({"proxy_enabled":"false"}),
        json!({"proxy":"socks5://localhost:1234"}),
        json!({"proxy":"http://"}),
        json!({"proxy":123}),
    ] {
        assert_eq!(api(&router, Some(invalid)).await.0, StatusCode::BAD_REQUEST);
    }
    let (_, on) = api(&router, Some(json!({"proxy_enabled":true}))).await;
    assert_eq!(on, body);
    let (_, auto) = api(&router, Some(json!({"proxy":""}))).await;
    assert!(auto["proxy"].is_null());
    assert_eq!(auto["proxy_enabled"], true);
    let saved = read(&d.0).unwrap();
    assert_eq!(saved["models"], json!([1]));
    assert_eq!(saved["client_version"], "1.2.3");
}
