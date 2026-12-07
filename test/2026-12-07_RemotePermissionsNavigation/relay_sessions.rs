use super::*;
use axum::{body::Body, http::{Request, Method, header::SET_COOKIE}};
use tower::ServiceExt;

const ORIGIN: &str = "https://relay.example.test";
fn fixture() -> (Registry, String) {
    let reg = Registry::in_memory().unwrap();
    reg.db().unwrap().execute("INSERT INTO accounts VALUES('owner','owner',1,NULL,NULL)", []).unwrap();
    let token = reg.session("owner").unwrap();
    (reg, token)
}
fn expiry(reg: &Registry, token: &str) -> i64 {
    reg.db().unwrap().query_row("SELECT expires FROM sessions WHERE code=?", [hash(token)], |r| r.get(0)).unwrap()
}
fn age(reg: &Registry, token: &str, until: i64) {
    reg.db().unwrap().execute("UPDATE sessions SET expires=? WHERE code=?", params![until,hash(token)]).unwrap();
}
async fn call(app: axum::Router, token: &str, method: Method, path: &str) -> axum::response::Response {
    app.oneshot(Request::builder().method(method).uri(path)
        .header("host", "relay.example.test").header("origin", ORIGIN)
        .header("cookie", format!("__Host-astrion_relay={token}"))
        .body(Body::empty()).unwrap()).await.unwrap()
}

#[tokio::test]
async fn browser_use_renews_database_and_both_cookies() {
    let (reg, token) = fixture();
    let app = crate::router(reg.clone(), ORIGIN).unwrap();
    let device = "d".repeat(32);
    let web = "w".repeat(43);
    {
        let db = reg.db().unwrap();
        db.execute("INSERT INTO devices VALUES(?,'owner','target','host',?,1,?,?)", params![device,vec![1u8;32],now()+86400,now()]).unwrap();
        db.execute("INSERT INTO web_sessions VALUES('handle',?,?,?)", params![hash(&web),device,hash(&token)]).unwrap();
    }
    age(&reg, &token, now()+60);
    let before = now();
    let response = app.oneshot(Request::builder().uri("/api/me").header("host","relay.example.test")
        .header("cookie", format!("__Host-astrion_relay={token}; __Host-astrion_web_{device}={web}"))
        .body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let cookies: Vec<_> = response.headers().get_all(SET_COOKIE).iter().map(|v|v.to_str().unwrap()).collect();
    assert!(cookies.iter().any(|v|v.starts_with("__Host-astrion_relay=") && v.contains("Max-Age=2592000")));
    assert!(cookies.iter().any(|v|v.starts_with(&format!("__Host-astrion_web_{device}=")) && v.contains("Max-Age=2592000")));
    assert!(expiry(&reg,&token) >= before + SESSION_IDLE_SECONDS);
}

#[tokio::test]
async fn expired_or_logged_out_login_never_revives() {
    let (reg, token) = fixture();
    let app = crate::router(reg.clone(), ORIGIN).unwrap();
    let deadline = now();
    age(&reg, &token, deadline);
    let response = call(app.clone(), &token, Method::GET, "/api/me").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get(SET_COOKIE).is_none());
    assert_eq!(expiry(&reg,&token), deadline);
    let token = reg.session("owner").unwrap();
    let response = call(app.clone(), &token, Method::POST, "/api/account/logout").await;
    assert!(response.status().is_success());
    for cookie in response.headers().get_all(SET_COOKIE) {
        assert!(!cookie.to_str().unwrap().contains("Max-Age=2592000"));
    }
    let response = call(app, &token, Method::GET, "/api/me").await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn device_heartbeat_and_static_assets_do_not_renew_login() {
    let (reg, token) = fixture();
    let app = crate::router(reg.clone(), ORIGIN).unwrap();
    for (method,path) in [(Method::POST,"/device/heartbeat"), (Method::GET,"/assets/view.js"), (Method::GET,"/assets/relay.js")] {
        let deadline = now()+60;
        age(&reg,&token,deadline);
        let response = call(app.clone(),&token,method,path).await;
        assert!(response.headers().get(SET_COOKIE).is_none(), "{path}");
        assert_eq!(expiry(&reg,&token),deadline,"{path}");
    }
}
