//! Isolation regressions for the Astrion Relay account and device registry.
//!
//! Every case drives the real [`astrion_relay::router`] through `tower::oneshot`
//! requests, so the Host/Origin guard, session cookie handling and JSON
//! contracts are exercised without a network listener. Most state lives in an
//! in-memory SQLite registry; the directory aging case uses a temporary on-disk
//! registry only to age a device's presence mark. Every credential is generated
//! inside the test process; nothing touches the user's data directory.

use astrion_relay::{Registry, router, router_with_android};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request,
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, HOST, ORIGIN},
    },
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use tower::ServiceExt;
use url::form_urlencoded;

// Android signing identities are private to the Relay crate. Compile the exact
// implementation here so the assetlinks statement and WebAuthn origin can be
// checked against the same public key without adding test-only product APIs.
#[derive(Debug)]
struct AndroidConfigError;
type Result<T> = std::result::Result<T, AndroidConfigError>;
fn invalid() -> AndroidConfigError {
    AndroidConfigError
}
#[path = "../../backend-rust/remote-relay/src/android.rs"]
mod android_source;

const RELAY_ORIGIN: &str = "https://relay.example.test";
const RELAY_HOST: &str = "relay.example.test";
const PASSWORD: &str = "isolation-regression-password";

/// A request aimed at the relay router.
struct Call {
    method: Method,
    path: String,
    host: String,
    origin: Option<String>,
    cookie: Option<String>,
    authorization: Option<String>,
    extra_headers: Vec<(String, String)>,
    body: Option<Value>,
}

impl Call {
    fn get(path: impl Into<String>) -> Self {
        Self {
            method: Method::GET,
            path: path.into(),
            host: RELAY_HOST.to_owned(),
            origin: None,
            cookie: None,
            authorization: None,
            extra_headers: Vec::new(),
            body: None,
        }
    }

    /// Browser-style mutation: carries the relay origin unless overridden.
    fn post(path: impl Into<String>, body: Option<Value>) -> Self {
        Self {
            method: Method::POST,
            path: path.into(),
            host: RELAY_HOST.to_owned(),
            origin: Some(RELAY_ORIGIN.to_owned()),
            cookie: None,
            authorization: None,
            extra_headers: Vec::new(),
            body,
        }
    }

    fn host(mut self, host: &str) -> Self {
        self.host = host.to_owned();
        self
    }

    fn origin(mut self, origin: Option<&str>) -> Self {
        self.origin = origin.map(str::to_owned);
        self
    }

    fn cookie(mut self, cookie: &str) -> Self {
        self.cookie = Some(cookie.to_owned());
        self
    }

    fn bearer(mut self, token: &str) -> Self {
        self.authorization = Some(format!("Bearer {token}"));
        self
    }

    fn header(mut self, name: &str, value: &str) -> Self {
        self.extra_headers.push((name.to_owned(), value.to_owned()));
        self
    }
}

/// A response parsed just enough for the assertions in this file.
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "response is not JSON ({error}); status={} body={}",
                self.status,
                self.text()
            )
        })
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// Returns the named cookie pair, if the response set one.
    fn cookie(&self, name: &str) -> Option<String> {
        let prefix = format!("{name}=");
        self.headers
            .iter()
            .filter(|(header, _)| header == "set-cookie")
            .filter_map(|(_, value)| value.strip_prefix(&prefix))
            .find_map(|value| {
                let token = value.split(';').next().unwrap_or_default();
                (!token.is_empty()).then(|| format!("{name}={token}"))
            })
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }
}

async fn send(app: &Router, call: Call) -> Reply {
    let mut request = Request::builder()
        .method(call.method)
        .uri(&call.path)
        .header(HOST, &call.host);
    if let Some(origin) = &call.origin {
        request = request.header(ORIGIN, origin);
    }
    if let Some(cookie) = &call.cookie {
        request = request.header(COOKIE, cookie);
    }
    if let Some(authorization) = &call.authorization {
        request = request.header(AUTHORIZATION, authorization);
    }
    for (name, value) in &call.extra_headers {
        request = request.header(name, value);
    }
    let payload = call.body.as_ref().map(Value::to_string).unwrap_or_default();
    let request = if payload.is_empty() {
        request.body(Body::empty()).expect("build request")
    } else {
        request
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(payload))
            .expect("build request")
    };

    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router accepts the request");
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_ascii_lowercase(),
                value.to_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let body = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("read response body")
        .to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

fn new_relay() -> (Router, String) {
    let registry = Registry::in_memory().expect("create in-memory registry");
    let invite = registry.bootstrap().expect("bootstrap relay");
    let app = router(registry, RELAY_ORIGIN).expect("build relay router");
    (app, invite)
}

/// A file-backed registry is needed only to age `devices.seen` deterministically.
fn new_directory_relay() -> (Router, String, std::path::PathBuf) {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "astrion-relay-directory-{}-{nonce}",
        std::process::id()
    ));
    let registry = Registry::open(&root).expect("create directory registry");
    let invite = registry.bootstrap().expect("bootstrap relay");
    let app = router(registry, RELAY_ORIGIN).expect("build relay router");
    (app, invite, root)
}

fn new_android_relay(
    signing_cert: Option<&str>,
) -> std::result::Result<Router, astrion_relay::Error> {
    let registry = Registry::in_memory().expect("create in-memory registry");
    registry.bootstrap().expect("bootstrap relay");
    router_with_android(registry, RELAY_ORIGIN, signing_cert)
}

fn android_signing_key() -> Vec<u8> {
    (0u8..32).collect()
}

fn continuous_fingerprint(key: &[u8]) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn colon_fingerprint(key: &[u8], uppercase: bool) -> String {
    key.iter()
        .map(|byte| {
            if uppercase {
                format!("{byte:02X}")
            } else {
                format!("{byte:02x}")
            }
        })
        .collect::<Vec<_>>()
        .join(":")
}

#[tokio::test]
async fn android_assetlinks_is_empty_when_unset_and_validates_configured_fingerprints() {
    // An absent deployment setting leaves a valid, empty declaration rather than
    // an incomplete Android app entry.
    let unset = new_android_relay(None).expect("build relay without Android signing cert");
    let reply = send(&unset, Call::get("/.well-known/assetlinks.json")).await;
    expect_status(&reply, 200, "assetlinks without Android signing cert");
    assert_eq!(reply.header("content-type"), Some("application/json"));
    assert_eq!(reply.json(), json!([]));

    let key = android_signing_key();
    let continuous = continuous_fingerprint(&key);
    let invalid_fingerprints = vec![
        String::new(),
        "   ".to_owned(),
        "0011".to_owned(),
        continuous[..63].to_owned(),
        format!("{continuous}00"),
        "g".repeat(64),
        format!("00:{}", &continuous[2..]),
        format!("{continuous}:"),
        format!("0x{continuous}"),
        format!("{}:", colon_fingerprint(&key, false)),
        colon_fingerprint(&key, false).replace(':', ";"),
    ];
    for value in invalid_fingerprints {
        assert!(
            new_android_relay(Some(&value)).is_err(),
            "expected invalid Android signing cert {value:?} to fail Relay startup"
        );
    }

    let expected_statement = json!({
        "relation": ["delegate_permission/common.get_login_creds"],
        "target": {
            "namespace": "android_app",
            "package_name": "com.cyjai.astrion.remote",
            "sha256_cert_fingerprints": [colon_fingerprint(&key, true)],
        }
    });
    let accepted = [
        continuous.clone(),
        colon_fingerprint(&key, false),
        colon_fingerprint(&key, true),
        format!("  {continuous}  "),
    ];
    for value in accepted {
        let app = new_android_relay(Some(&value)).unwrap_or_else(|error| {
            panic!("expected valid Android signing cert {value:?}: {error}")
        });
        let reply = send(&app, Call::get("/.well-known/assetlinks.json")).await;
        expect_status(&reply, 200, "assetlinks with Android signing cert");
        assert_eq!(reply.header("content-type"), Some("application/json"));
        assert_eq!(
            reply.json(),
            json!([expected_statement.clone()]),
            "assetlinks for configured fingerprint {value:?}"
        );
    }
}

#[test]
fn android_assetlinks_statement_and_webauthn_origin_use_the_same_public_key() {
    let key = android_signing_key();
    let continuous = continuous_fingerprint(&key);
    let colonized = colon_fingerprint(&key, false);
    let from_continuous = android_source::AndroidApp::from_fingerprint(&continuous)
        .expect("continuous Android certificate fingerprint");
    let from_colon = android_source::AndroidApp::from_fingerprint(&colonized)
        .expect("colon-separated Android certificate fingerprint");

    let expected_origin = format!("android:apk-key-hash:{}", URL_SAFE_NO_PAD.encode(&key));
    assert_eq!(
        from_continuous
            .origin()
            .expect("Android WebAuthn origin")
            .as_str(),
        expected_origin
    );
    assert_eq!(
        from_colon
            .origin()
            .expect("colon Android WebAuthn origin")
            .as_str(),
        expected_origin
    );

    let statement = from_continuous.statement();
    assert_eq!(
        statement["relation"],
        json!(["delegate_permission/common.get_login_creds"])
    );
    assert_eq!(statement["target"]["namespace"], "android_app");
    assert_eq!(
        statement["target"]["package_name"],
        "com.cyjai.astrion.remote"
    );
    assert_eq!(
        statement["target"]["sha256_cert_fingerprints"],
        json!([colon_fingerprint(&key, true)])
    );
    assert_eq!(from_colon.statement(), statement);

    // The declared fingerprint and the WebAuthn android: origin both decode to
    // the same 32-byte signing key.
    let declared = statement["target"]["sha256_cert_fingerprints"][0]
        .as_str()
        .expect("declared certificate fingerprint");
    let declared_bytes = declared
        .split(':')
        .map(|part| u8::from_str_radix(part, 16).expect("hex fingerprint component"))
        .collect::<Vec<_>>();
    assert_eq!(declared_bytes, key);
    let origin_key = expected_origin
        .strip_prefix("android:apk-key-hash:")
        .expect("Android WebAuthn origin prefix");
    assert_eq!(
        URL_SAFE_NO_PAD
            .decode(origin_key)
            .expect("base64url WebAuthn origin key"),
        key
    );
}

fn expect_status(reply: &Reply, expected: u16, context: &str) {
    assert_eq!(
        reply.status,
        expected,
        "{context}: expected HTTP {expected}, got {} with body {}",
        reply.status,
        reply.text()
    );
}

fn expect_client_error(reply: &Reply, context: &str) {
    assert!(
        (400..500).contains(&reply.status),
        "{context}: expected a 4xx rejection, got {} with body {}",
        reply.status,
        reply.text()
    );
}

fn session_cookie(reply: &Reply, context: &str) -> String {
    reply.cookie("__Host-astrion_relay").unwrap_or_else(|| {
        panic!(
            "{context}: expected a __Host-astrion_relay cookie; status={} body={}",
            reply.status,
            reply.text()
        )
    })
}

fn device_web_cookie_name(device_id: &str) -> String {
    format!("__Host-astrion_web_{device_id}")
}

fn web_cookie(reply: &Reply, device_id: &str, context: &str) -> String {
    let name = device_web_cookie_name(device_id);
    reply.cookie(&name).unwrap_or_else(|| {
        panic!(
            "{context}: expected a {name} cookie; status={} body={}",
            reply.status,
            reply.text()
        )
    })
}

fn claim_view(reply: &Reply, context: &str) -> String {
    reply.json()["view"]
        .as_str()
        .unwrap_or_else(|| panic!("{context}: claim/context must return a view token"))
        .to_owned()
}

/// One browser tab's derived web session: both cookies plus the bookmark that
/// must travel in `X-Astrion-Window` for every brokered HTTP call. Keeping the
/// three values together prevents tests from accidentally mixing tabs.
struct BrowserSession {
    account_cookie: String,
    device_id: String,
    device_cookie: String,
    view: String,
}

impl BrowserSession {
    fn claim(account_cookie: &str, device_id: &str, reply: &Reply, context: &str) -> Self {
        Self {
            account_cookie: account_cookie.to_owned(),
            device_id: device_id.to_owned(),
            device_cookie: web_cookie(reply, device_id, context),
            view: claim_view(reply, context),
        }
    }

    fn cookies(&self) -> String {
        web_cookie_header(&self.account_cookie, &self.device_cookie)
    }

    fn read(&self, host_path: &str) -> Call {
        web_read(
            &self.account_cookie,
            &self.device_id,
            &self.device_cookie,
            &self.view,
            host_path,
        )
    }

    fn read_on(&self, device_id: &str, host_path: &str) -> Call {
        web_read(
            &self.account_cookie,
            device_id,
            &self.device_cookie,
            &self.view,
            host_path,
        )
    }

    fn read_with_cookie(&self, device_cookie: &str, host_path: &str) -> Call {
        web_read(
            &self.account_cookie,
            &self.device_id,
            device_cookie,
            &self.view,
            host_path,
        )
    }

    fn read_with_window(&self, window: &str, host_path: &str) -> Call {
        web_read(
            &self.account_cookie,
            &self.device_id,
            &self.device_cookie,
            window,
            host_path,
        )
    }

    fn read_without_window(&self, host_path: &str) -> Call {
        web_http_get(&self.device_id, host_path)
            .cookie(&self.cookies())
            .header("x-astrion-view", "1")
    }

    fn mutation(&self, host_path: &str, body: Option<Value>) -> Call {
        web_mutation(
            &self.account_cookie,
            &self.device_id,
            &self.device_cookie,
            &self.view,
            host_path,
            body,
        )
    }
}

fn clears_cookie(reply: &Reply, name: &str) -> bool {
    let prefix = format!("{name}=;");
    reply
        .headers
        .iter()
        .any(|(header, value)| header == "set-cookie" && value.starts_with(&prefix))
}

fn credentials(name: &str, invite: Option<&str>) -> Value {
    let mut body = json!({"name": name, "password": PASSWORD});
    if let Some(invite) = invite {
        body["invite"] = json!(invite);
    }
    body
}

async fn signup(app: &Router, name: &str, invite: Option<&str>) -> Reply {
    send(
        app,
        Call::post("/api/account/password", Some(credentials(name, invite))),
    )
    .await
}

async fn login_with(app: &Router, name: &str, password: &str) -> Reply {
    send(
        app,
        Call::post(
            "/api/account/password",
            Some(json!({"name": name, "password": password})),
        ),
    )
    .await
}

async fn me(app: &Router, cookie: &str) -> Reply {
    send(app, Call::get("/api/me").cookie(cookie)).await
}

async fn enroll(app: &Router, code: &str, name: &str, kind: &str, public_key: &str) -> Reply {
    send(
        app,
        Call::post(
            "/device/enroll",
            Some(json!({"name": name, "kind": kind, "code": code, "public_key": public_key})),
        )
        .origin(None),
    )
    .await
}

async fn enrollment_code(app: &Router, cookie: &str) -> String {
    let reply = send(
        app,
        Call::post("/api/enrollments", Some(json!({}))).cookie(cookie),
    )
    .await;
    expect_status(&reply, 200, "enrollment");
    reply.json()["code"]
        .as_str()
        .expect("enrollment code")
        .to_owned()
}

fn device_route(device_id: &str, suffix: &str) -> String {
    format!("/d/{device_id}/{suffix}")
}

fn open_route(device_id: &str) -> String {
    device_route(device_id, ".astrion/open")
}

fn claim_route(device_id: &str) -> String {
    device_route(device_id, ".astrion/claim")
}

fn context_route(device_id: &str) -> String {
    device_route(device_id, ".astrion/context")
}

fn outer_route(device_id: &str) -> String {
    format!("/d/{device_id}/")
}

fn http_route(device_id: &str, host_path: &str) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair("path", host_path);
    format!("/d/{device_id}/.astrion/http?{}", query.finish())
}

fn ticket_url(device_id: &str) -> String {
    format!("{RELAY_ORIGIN}{}", open_route(device_id))
}

fn web_cookie_header(account_cookie: &str, web_cookie: &str) -> String {
    format!("{account_cookie}; {web_cookie}")
}

async fn open_ticket(app: &Router, cookie: &str, device_id: &str) -> Reply {
    send(
        app,
        Call::post(format!("/api/devices/{device_id}/open"), None).cookie(cookie),
    )
    .await
}

fn ticket_code(reply: &Reply, device_id: &str) -> String {
    let url = reply.json()["url"].as_str().expect("ticket url").to_owned();
    let prefix = format!("{}#", ticket_url(device_id));
    let code = url
        .strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("ticket url {url} does not start with {prefix}"))
        .to_owned();
    assert_eq!(code.len(), 43, "ticket code is a URL-safe token");
    code
}

async fn claim(app: &Router, account_cookie: &str, device_id: &str, code: &str) -> Reply {
    claim_with(app, account_cookie, device_id, code, None).await
}

async fn claim_with(
    app: &Router,
    account_cookie: &str,
    device_id: &str,
    code: &str,
    previous: Option<&str>,
) -> Reply {
    let mut cookie = account_cookie.to_owned();
    if let Some(previous) = previous {
        cookie.push_str("; ");
        cookie.push_str(previous);
    }
    send(
        app,
        Call::post(claim_route(device_id), Some(json!({"code": code})))
            .cookie(&cookie)
            .origin(Some(RELAY_ORIGIN)),
    )
    .await
}

fn web_http_get(device_id: &str, host_path: &str) -> Call {
    Call::get(http_route(device_id, host_path))
}

fn web_http_post(device_id: &str, host_path: &str, body: Option<Value>) -> Call {
    Call::post(http_route(device_id, host_path), body)
}

fn web_read(
    account_cookie: &str,
    device_id: &str,
    web_cookie: &str,
    window: &str,
    host_path: &str,
) -> Call {
    web_http_get(device_id, host_path)
        .cookie(&web_cookie_header(account_cookie, web_cookie))
        .header("x-astrion-view", "1")
        .header("x-astrion-window", window)
}

fn web_mutation(
    account_cookie: &str,
    device_id: &str,
    web_cookie: &str,
    window: &str,
    host_path: &str,
    body: Option<Value>,
) -> Call {
    web_http_post(device_id, host_path, body)
        .cookie(&web_cookie_header(account_cookie, web_cookie))
        .header("x-astrion-view", "1")
        .header("x-astrion-window", window)
}

async fn pull(app: &Router, token: &str) -> Reply {
    send(
        app,
        Call::post("/device/web/pull", None)
            .bearer(token)
            .origin(None),
    )
    .await
}

async fn done(app: &Router, token: &str, reply: Value) -> Reply {
    send(
        app,
        Call::post("/device/web/done", Some(reply))
            .bearer(token)
            .origin(None),
    )
    .await
}

async fn heartbeat_with_shares(app: &Router, token: &str, shares: Value) -> Reply {
    send(
        app,
        Call::post("/device/heartbeat", Some(json!({"shares": shares})))
            .bearer(token)
            .origin(None),
    )
    .await
}

async fn heartbeat(app: &Router, token: &str) -> Reply {
    heartbeat_with_shares(app, token, json!([])).await
}

async fn directory(app: &Router, token: &str) -> Reply {
    send(
        app,
        Call::post("/device/directory", Some(json!({})))
            .bearer(token)
            .origin(None),
    )
    .await
}

fn assert_public_workspace(
    entry: &Value,
    device: &str,
    device_name: &str,
    share: &str,
    name: &str,
) {
    assert_eq!(entry["device"], device);
    assert_eq!(entry["device_name"], device_name);
    assert_eq!(entry["share"], share);
    assert_eq!(entry["name"], name);
    assert_eq!(
        entry["fingerprint"].as_str().expect("fingerprint").len(),
        43,
        "directory fingerprint must be the public key fingerprint: {entry}"
    );
    let mut keys = entry
        .as_object()
        .expect("directory entry object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["device", "device_name", "fingerprint", "name", "share"],
        "directory must expose only public share identity: {entry}"
    );
}

fn assert_public_device(entry: &Value, device: &str, device_name: &str, online: bool) {
    assert_eq!(entry["device"], device);
    assert_eq!(entry["device_name"], device_name);
    assert_eq!(
        entry["online"].as_bool(),
        Some(online),
        "device online: {entry}"
    );
    let mut keys = entry
        .as_object()
        .expect("device entry object")
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(
        keys,
        vec!["device", "device_name", "online"],
        "directory devices must expose only public device identity: {entry}"
    );
}

fn assert_devices(reply: &Value, expected: &[(&str, &str, bool)]) {
    let devices = reply["devices"].as_array().expect("devices array");
    assert_eq!(devices.len(), expected.len(), "unexpected devices: {reply}");
    for (entry, (device, name, online)) in devices.iter().zip(expected) {
        assert_public_device(entry, device, name, *online);
    }
}

/// Enrolls, approves and proves one synthetic device, then refreshes its online mark.
async fn pair_device(
    app: &Router,
    account_cookie: &str,
    name: &str,
    kind: &str,
) -> (String, String) {
    let code = enrollment_code(app, account_cookie).await;
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).expect("generate test key");
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("load test key");
    let public_key = URL_SAFE_NO_PAD.encode(keypair.public_key().as_ref());
    let enrolled = enroll(app, &code, name, kind, &public_key).await;
    expect_status(&enrolled, 200, "device enroll for pairing");
    let device_id = enrolled.json()["id"]
        .as_str()
        .expect("device id")
        .to_owned();

    let approved = send(
        app,
        Call::post(format!("/api/devices/{device_id}/approve"), None).cookie(account_cookie),
    )
    .await;
    expect_status(&approved, 200, "approve paired device");

    let challenge_reply = send(
        app,
        Call::post("/device/challenge", Some(json!({"id": device_id}))).origin(None),
    )
    .await;
    expect_status(&challenge_reply, 200, "challenge paired device");
    let challenge = challenge_reply.json()["challenge"]
        .as_str()
        .expect("challenge")
        .to_owned();
    let message = format!("astrion-device-v1\n{RELAY_ORIGIN}\n{device_id}\n{challenge}");
    let signature = URL_SAFE_NO_PAD.encode(keypair.sign(message.as_bytes()).as_ref());
    let proof = send(
        app,
        Call::post(
            "/device/prove",
            Some(json!({"id": device_id, "challenge": challenge, "signature": signature})),
        )
        .origin(None),
    )
    .await;
    expect_status(&proof, 200, "prove paired device");
    let token = proof.json()["token"]
        .as_str()
        .expect("device token")
        .to_owned();
    expect_status(&heartbeat(app, &token).await, 200, "paired heartbeat");
    (device_id, token)
}

/// Enrolls a device without approving it, so it must never enter the directory.
async fn enroll_unapproved_device(
    app: &Router,
    account_cookie: &str,
    name: &str,
    kind: &str,
) -> String {
    let code = enrollment_code(app, account_cookie).await;
    let public_key = URL_SAFE_NO_PAD.encode([0x5Au8; 32]);
    let enrolled = enroll(app, &code, name, kind, &public_key).await;
    expect_status(&enrolled, 200, "unapproved device enroll");
    enrolled.json()["id"]
        .as_str()
        .expect("unapproved device id")
        .to_owned()
}

/// Runs one web request whose Host reply is empty, returning the web handle the relay assigned.
async fn web_session_handle(
    app: &Router,
    token: &str,
    session: &BrowserSession,
    path: &str,
) -> String {
    let task = {
        let app = app.clone();
        let call = session.read(path);
        tokio::spawn(async move { send(&app, call).await })
    };
    let pulled = pull(app, token).await;
    expect_status(&pulled, 200, "pull for web session");
    let request = pulled.json()["request"].clone();
    let request_id = request["id"].as_str().expect("request id").to_owned();
    assert_eq!(request["path"], path);
    let resolved = done(
        app,
        token,
        json!({
            "id": request_id,
            "status": 200,
            "headers": [],
            "body": URL_SAFE_NO_PAD.encode(b"ok"),
        }),
    )
    .await;
    expect_status(&resolved, 200, "done for web session");
    let reply = task.await.expect("web task");
    expect_status(&reply, 200, "web request for session handle");
    request["session"]
        .as_str()
        .expect("web session handle")
        .to_owned()
}

#[tokio::test]
async fn bootstrap_invite_reuse_and_login_logout() {
    let (app, invite) = new_relay();
    assert_eq!(
        invite.len(),
        43,
        "bootstrap invite is a URL-safe 32-byte token"
    );

    // The first account signs up with the one-time bootstrap invite and becomes admin.
    let registered = signup(&app, "admin", Some(&invite)).await;
    expect_status(&registered, 200, "admin signup");
    let signup_cookie = session_cookie(&registered, "admin signup");
    assert_eq!(registered.json()["ok"], true);

    // The invite is consumed: replaying it for another account is denied.
    let replay = signup(&app, "replay", Some(&invite)).await;
    expect_status(&replay, 403, "invite replay");
    assert_eq!(replay.json()["error"], "Access denied");

    // Normal password login works and produces an independent session.
    let login = login_with(&app, "admin", PASSWORD).await;
    expect_status(&login, 200, "password login");
    let login_cookie = session_cookie(&login, "password login");
    assert_ne!(
        login_cookie, signup_cookie,
        "each login gets a fresh session"
    );

    let profile = me(&app, &login_cookie).await;
    expect_status(&profile, 200, "profile");
    let profile = profile.json();
    assert_eq!(profile["name"], "admin");
    assert_eq!(profile["admin"], true);
    assert_eq!(profile["devices"], json!([]));

    // Wrong password and unknown account look the same to the caller.
    expect_status(
        &login_with(&app, "admin", "definitely-not-the-password").await,
        401,
        "wrong password",
    );
    expect_status(
        &login_with(&app, "missing", PASSWORD).await,
        401,
        "unknown account",
    );

    // A well-formed but unknown cookie is not a session.
    let forged = format!("__Host-astrion_relay={}", "A".repeat(43));
    expect_status(&me(&app, &forged).await, 401, "forged cookie");

    // Logout revokes only the session it is given; the signup session survives.
    let logout = send(
        &app,
        Call::post("/api/account/logout", None).cookie(&login_cookie),
    )
    .await;
    expect_status(&logout, 200, "logout");
    expect_status(&me(&app, &login_cookie).await, 401, "logged-out session");
    expect_status(
        &me(&app, &signup_cookie).await,
        200,
        "other session survives logout",
    );
}

#[tokio::test]
async fn cross_account_actions_are_denied() {
    let (app, invite) = new_relay();
    let admin_cookie = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");

    // Admin mints an invite; the member registers with it.
    let invite_reply = send(
        &app,
        Call::post("/api/invites", Some(json!({}))).cookie(&admin_cookie),
    )
    .await;
    expect_status(&invite_reply, 200, "admin invite");
    let invitation = invite_reply.json()["code"]
        .as_str()
        .expect("invite code")
        .to_owned();
    assert_eq!(invitation.len(), 43);

    let member_cookie = session_cookie(
        &signup(&app, "member", Some(&invitation)).await,
        "member signup",
    );
    let member_profile = me(&app, &member_cookie).await.json();
    assert_eq!(member_profile["admin"], false);
    assert_eq!(member_profile["devices"], json!([]));

    // Non-admins cannot mint invites.
    let member_invite = send(
        &app,
        Call::post("/api/invites", Some(json!({}))).cookie(&member_cookie),
    )
    .await;
    expect_status(&member_invite, 403, "member invite");

    // Admin enrolls a device; only the admin account may see it.
    let enrollment = send(
        &app,
        Call::post("/api/enrollments", Some(json!({}))).cookie(&admin_cookie),
    )
    .await;
    expect_status(&enrollment, 200, "admin enrollment");
    let code = enrollment.json()["code"]
        .as_str()
        .expect("enrollment code")
        .to_owned();
    let public_key = URL_SAFE_NO_PAD.encode([7u8; 32]);
    let enrolled = enroll(&app, &code, "admin-laptop", "host", &public_key).await;
    expect_status(&enrolled, 200, "admin device enroll");
    let device_id = enrolled.json()["id"]
        .as_str()
        .expect("device id")
        .to_owned();

    assert_eq!(
        me(&app, &admin_cookie).await.json()["devices"]
            .as_array()
            .expect("admin devices")
            .len(),
        1
    );
    assert!(
        me(&app, &member_cookie).await.json()["devices"]
            .as_array()
            .expect("member devices")
            .is_empty(),
        "one account must not see another account's devices"
    );

    // A different account cannot approve or revoke the admin's device.
    let foreign_approve = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/approve"), None).cookie(&member_cookie),
    )
    .await;
    expect_status(&foreign_approve, 403, "cross-account approve");
    let foreign_revoke = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/revoke"), None).cookie(&member_cookie),
    )
    .await;
    expect_status(&foreign_revoke, 403, "cross-account revoke");

    let devices = me(&app, &admin_cookie).await.json();
    assert_eq!(
        devices["devices"][0]["approved"], false,
        "a foreign approve must not change the device"
    );

    // The owner can approve; a foreign revoke still does nothing.
    let owner_approve = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/approve"), None).cookie(&admin_cookie),
    )
    .await;
    expect_status(&owner_approve, 200, "owner approve");
    let foreign_revoke = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/revoke"), None).cookie(&member_cookie),
    )
    .await;
    expect_status(&foreign_revoke, 403, "foreign revoke after approve");
    let devices = me(&app, &admin_cookie).await.json();
    assert_eq!(devices["devices"].as_array().expect("devices").len(), 1);
    assert_eq!(devices["devices"][0]["approved"], true);

    // The owner can revoke, and the device disappears from their account.
    let owner_revoke = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/revoke"), None).cookie(&admin_cookie),
    )
    .await;
    expect_status(&owner_revoke, 200, "owner revoke");
    assert!(
        me(&app, &admin_cookie).await.json()["devices"]
            .as_array()
            .expect("devices")
            .is_empty()
    );
}

#[tokio::test]
async fn device_directory_lists_only_public_shares_from_the_same_account() {
    // A file-backed registry lets the test age one device deterministically
    // without sleeping for the 45-second online window.
    let (app, invite, relay_root) = new_directory_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");

    // A second account is needed to prove the directory never crosses owners.
    let invite_reply = send(
        &app,
        Call::post("/api/invites", Some(json!({}))).cookie(&admin),
    )
    .await;
    expect_status(&invite_reply, 200, "admin invite");
    let invitation = invite_reply.json()["code"]
        .as_str()
        .expect("invite code")
        .to_owned();
    let member = session_cookie(
        &signup(&app, "member", Some(&invitation)).await,
        "member signup",
    );

    // Same-account devices cover the directory's three visibility states:
    // online with shares, online without shares, and offline with shares.
    let (device_a, token_a) = pair_device(&app, &admin, "Alpha device", "host").await;
    let (device_b, token_b) = pair_device(&app, &admin, "Beta device", "host").await;
    let (device_c, token_c) = pair_device(&app, &member, "Other account device", "host").await;
    let (device_d, _) = pair_device(&app, &admin, "Delta device", "host").await;
    let (device_e, token_e) = pair_device(&app, &admin, "Echo device", "host").await;
    let device_f = enroll_unapproved_device(&app, &admin, "Foxtrot device", "host").await;

    let share_a = "11111111-1111-4111-8111-111111111111";
    let share_b = "22222222-2222-4222-8222-222222222222";
    let share_c = "33333333-3333-4333-8333-333333333333";
    let share_e = "55555555-5555-4555-8555-555555555555";
    let local_path_a = "/Users/astrion-e2e/private/alpha";
    let local_path_b = "/Users/astrion-e2e/private/beta";
    let local_path_c = "/Users/astrion-e2e/private/other";
    let local_path_e = "/Users/astrion-e2e/private/echo";

    // Heartbeats carry only the public share id/name. The local paths stay in
    // the test process, and the response scans below prove the relay does not
    // invent or echo a path field.
    expect_status(
        &heartbeat_with_shares(
            &app,
            &token_a,
            json!([{"id": share_a, "name": "Alpha workspace"}]),
        )
        .await,
        200,
        "publish Alpha share",
    );
    expect_status(
        &heartbeat_with_shares(
            &app,
            &token_b,
            json!([{"id": share_b, "name": "Beta workspace"}]),
        )
        .await,
        200,
        "publish Beta share",
    );
    expect_status(
        &heartbeat_with_shares(
            &app,
            &token_c,
            json!([{"id": share_c, "name": "Other account workspace"}]),
        )
        .await,
        200,
        "publish foreign-account share",
    );
    expect_status(
        &heartbeat_with_shares(
            &app,
            &token_e,
            json!([{"id": share_e, "name": "Echo workspace"}]),
        )
        .await,
        200,
        "publish offline share",
    );

    // Echo's share remains stored, but its presence mark is older than the
    // 45-second online cutoff. Direct SQL avoids a 45-second test sleep.
    let db = rusqlite::Connection::open(relay_root.join("relay.sqlite3"))
        .expect("open directory registry database");
    db.busy_timeout(std::time::Duration::from_secs(5))
        .expect("set sqlite busy timeout");
    let aged = db
        .execute("UPDATE devices SET seen=0 WHERE id=?1", [&device_e])
        .expect("age offline device");
    assert_eq!(aged, 1, "offline fixture must update exactly one device");
    drop(db);

    // Foxtrot is enrolled but not approved: it exists in the account, but the
    // device directory must not expose pending devices.
    let admin_profile = me(&app, &admin).await.json();
    let pending = admin_profile["devices"]
        .as_array()
        .expect("admin devices array")
        .iter()
        .find(|entry| entry["id"] == device_f.as_str())
        .expect("pending device must remain listed in account settings");
    assert_eq!(pending["approved"], false);

    let seen_by_b = directory(&app, &token_b).await;
    expect_status(&seen_by_b, 200, "same-account directory from Beta");
    let seen_by_b = seen_by_b.json();
    let entries = seen_by_b["workspaces"]
        .as_array()
        .expect("workspaces array");
    assert_eq!(
        entries.len(),
        1,
        "Beta must see exactly Alpha's online share: {seen_by_b}"
    );
    assert_public_workspace(
        &entries[0],
        &device_a,
        "Alpha device",
        share_a,
        "Alpha workspace",
    );
    assert_devices(
        &seen_by_b,
        &[
            (device_a.as_str(), "Alpha device", true),
            (device_d.as_str(), "Delta device", true),
            (device_e.as_str(), "Echo device", false),
        ],
    );
    let body = seen_by_b.to_string();
    assert!(
        !body.contains(local_path_a),
        "directory leaked Alpha's local path: {body}"
    );
    assert!(
        !body.contains(local_path_e),
        "directory leaked Echo's local path: {body}"
    );
    assert!(
        !body.contains(share_c),
        "directory leaked another account's share: {body}"
    );
    assert!(
        !body.contains(&device_c),
        "directory leaked another account's device: {body}"
    );
    assert!(
        !body.contains(&device_f),
        "directory exposed an unapproved device: {body}"
    );
    assert!(
        !body.contains("\"path\""),
        "directory exposed a path field: {body}"
    );

    let seen_by_a = directory(&app, &token_a).await;
    expect_status(&seen_by_a, 200, "same-account directory from Alpha");
    let seen_by_a = seen_by_a.json();
    let entries = seen_by_a["workspaces"]
        .as_array()
        .expect("workspaces array");
    assert_eq!(
        entries.len(),
        1,
        "Alpha must see exactly Beta's share, never its own: {seen_by_a}"
    );
    assert_public_workspace(
        &entries[0],
        &device_b,
        "Beta device",
        share_b,
        "Beta workspace",
    );
    assert_devices(
        &seen_by_a,
        &[
            (device_b.as_str(), "Beta device", true),
            (device_d.as_str(), "Delta device", true),
            (device_e.as_str(), "Echo device", false),
        ],
    );
    let body = seen_by_a.to_string();
    assert!(
        !body.contains(local_path_b),
        "directory leaked Beta's local path: {body}"
    );
    assert!(
        !body.contains(local_path_e),
        "directory leaked Echo's local path: {body}"
    );
    assert!(
        !body.contains(&device_c),
        "directory leaked another account's device: {body}"
    );
    assert!(
        !body.contains(&device_f),
        "directory exposed an unapproved device: {body}"
    );
    assert!(
        !body.contains("\"path\""),
        "directory exposed a path field: {body}"
    );

    let seen_by_c = directory(&app, &token_c).await;
    expect_status(&seen_by_c, 200, "foreign-account directory");
    let seen_by_c = seen_by_c.json();
    assert!(
        seen_by_c["workspaces"]
            .as_array()
            .expect("workspaces array")
            .is_empty(),
        "another account must not see the shared directories"
    );
    assert_devices(&seen_by_c, &[]);
    let body = seen_by_c.to_string();
    assert!(
        !body.contains(local_path_c),
        "foreign-account directory leaked its own local path: {body}"
    );
    assert!(
        !body.contains(share_a) && !body.contains(share_b) && !body.contains(share_e),
        "another account must not see the admin shares: {body}"
    );

    // A heartbeat with an empty share list withdraws the published workspace,
    // but Alpha remains a visible online peer with no workspaces.
    expect_status(
        &heartbeat_with_shares(&app, &token_a, json!([])).await,
        200,
        "withdraw Alpha share",
    );
    let after_withdraw = directory(&app, &token_b).await;
    expect_status(&after_withdraw, 200, "directory after withdrawal");
    let after_withdraw = after_withdraw.json();
    assert!(
        after_withdraw["workspaces"]
            .as_array()
            .expect("workspaces array")
            .is_empty(),
        "withdrawing a share must remove it from the peer directory"
    );
    assert_devices(
        &after_withdraw,
        &[
            (device_a.as_str(), "Alpha device", true),
            (device_d.as_str(), "Delta device", true),
            (device_e.as_str(), "Echo device", false),
        ],
    );

    // Republish so the following revoke assertion starts from a visible share.
    expect_status(
        &heartbeat_with_shares(
            &app,
            &token_a,
            json!([{"id": share_a, "name": "Alpha workspace"}]),
        )
        .await,
        200,
        "republish Alpha share",
    );
    let republished = directory(&app, &token_b).await;
    expect_status(&republished, 200, "directory after republish");
    let republished = republished.json();
    assert_eq!(
        republished["workspaces"]
            .as_array()
            .expect("workspaces array")
            .len(),
        1,
        "republished share must be visible again"
    );
    assert_devices(
        &republished,
        &[
            (device_a.as_str(), "Alpha device", true),
            (device_d.as_str(), "Delta device", true),
            (device_e.as_str(), "Echo device", false),
        ],
    );

    let revoked = send(
        &app,
        Call::post(format!("/api/devices/{device_a}/revoke"), None).cookie(&admin),
    )
    .await;
    expect_status(&revoked, 200, "revoke Alpha device");
    let after_revoke = directory(&app, &token_b).await;
    expect_status(&after_revoke, 200, "directory after device revoke");
    let after_revoke = after_revoke.json();
    assert!(
        after_revoke["workspaces"]
            .as_array()
            .expect("workspaces array")
            .is_empty(),
        "revoking the provider device must remove its shares from the peer directory"
    );
    assert_devices(
        &after_revoke,
        &[
            (device_d.as_str(), "Delta device", true),
            (device_e.as_str(), "Echo device", false),
        ],
    );
    expect_status(
        &directory(&app, &token_a).await,
        403,
        "revoked provider directory token",
    );

    drop(app);
    std::fs::remove_dir_all(&relay_root).expect("remove temporary directory registry");
}

#[tokio::test]
async fn origin_and_host_guards_reject_foreign_callers() {
    let (app, invite) = new_relay();
    let signup_body = credentials("admin", Some(&invite));

    // Browser mutations must carry the exact configured origin.
    let no_origin = send(
        &app,
        Call::post("/api/account/password", Some(signup_body.clone())).origin(None),
    )
    .await;
    expect_status(&no_origin, 403, "signup without Origin");
    let evil_origin = send(
        &app,
        Call::post("/api/account/password", Some(signup_body.clone()))
            .origin(Some("https://evil.example.test")),
    )
    .await;
    expect_status(&evil_origin, 403, "signup with foreign Origin");
    let http_origin = send(
        &app,
        Call::post("/api/account/password", Some(signup_body.clone()))
            .origin(Some("http://relay.example.test")),
    )
    .await;
    expect_status(&http_origin, 403, "signup with http Origin");

    // The same body at the relay origin is accepted.
    let registered = send(&app, Call::post("/api/account/password", Some(signup_body))).await;
    expect_status(&registered, 200, "signup at relay Origin");
    let cookie = session_cookie(&registered, "signup");

    // Valid credentials are still rejected before the handler when Origin is wrong.
    let login_body = json!({"name": "admin", "password": PASSWORD});
    let no_origin = send(
        &app,
        Call::post("/api/account/password", Some(login_body.clone())).origin(None),
    )
    .await;
    expect_status(&no_origin, 403, "login without Origin");
    let evil_origin = send(
        &app,
        Call::post("/api/account/password", Some(login_body.clone()))
            .origin(Some("https://evil.example.test")),
    )
    .await;
    expect_status(&evil_origin, 403, "login with foreign Origin");
    let accepted = send(&app, Call::post("/api/account/password", Some(login_body))).await;
    expect_status(&accepted, 200, "login at relay Origin");

    // Host pinning applies to reads as well.
    let wrong_host = send(
        &app,
        Call::get("/api/me")
            .cookie(&cookie)
            .host("evil.example.test"),
    )
    .await;
    expect_status(&wrong_host, 403, "read with wrong Host");
    expect_status(&me(&app, &cookie).await, 200, "read with relay Host");

    // Device enrollment is not a browser mutation: it needs the relay authority
    // but no Origin header.
    let enrollment = send(
        &app,
        Call::post("/api/enrollments", Some(json!({}))).cookie(&cookie),
    )
    .await;
    expect_status(&enrollment, 200, "enrollment");
    let code = enrollment.json()["code"]
        .as_str()
        .expect("enrollment code")
        .to_owned();
    let public_key = URL_SAFE_NO_PAD.encode([9u8; 32]);
    let enroll_body =
        json!({"name": "guard-host", "kind": "host", "code": code, "public_key": public_key});
    let wrong_host = send(
        &app,
        Call::post("/device/enroll", Some(enroll_body.clone()))
            .origin(None)
            .host("evil.example.test"),
    )
    .await;
    expect_status(&wrong_host, 403, "device enroll with wrong Host");
    let enrolled = send(
        &app,
        Call::post("/device/enroll", Some(enroll_body)).origin(None),
    )
    .await;
    expect_status(&enrolled, 200, "device enroll without Origin");
}

#[tokio::test]
async fn device_approval_and_revocation_invalidate_access() {
    let (app, invite) = new_relay();
    let cookie = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");

    // Ephemeral Ed25519 identity created for this test only.
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).expect("generate test key");
    let keypair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("load test key");
    let public_key = URL_SAFE_NO_PAD.encode(keypair.public_key().as_ref());

    let enrollment = send(
        &app,
        Call::post("/api/enrollments", Some(json!({}))).cookie(&cookie),
    )
    .await;
    expect_status(&enrollment, 200, "enrollment");
    let enrollment = enrollment.json();
    let code = enrollment["code"]
        .as_str()
        .expect("enrollment code")
        .to_owned();
    assert_eq!(enrollment["expires_in"], 300);

    let enrolled = enroll(&app, &code, "test-runner", "runner", &public_key).await;
    expect_status(&enrolled, 200, "device enroll");
    let device_id = enrolled.json()["id"]
        .as_str()
        .expect("device id")
        .to_owned();

    // Enrollment codes are single use.
    let replay = enroll(
        &app,
        &code,
        "replay-runner",
        "runner",
        &URL_SAFE_NO_PAD.encode([0x42u8; 32]),
    )
    .await;
    expect_status(&replay, 403, "enrollment replay");

    // A pending device is listed but cannot obtain a challenge.
    let devices = me(&app, &cookie).await.json();
    assert_eq!(devices["devices"][0]["id"], device_id);
    assert_eq!(devices["devices"][0]["approved"], false);
    let pending_challenge = send(
        &app,
        Call::post("/device/challenge", Some(json!({"id": device_id}))).origin(None),
    )
    .await;
    expect_status(&pending_challenge, 403, "challenge while pending");

    // The owner approves it.
    let approved = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/approve"), None).cookie(&cookie),
    )
    .await;
    expect_status(&approved, 200, "approve");
    assert_eq!(
        me(&app, &cookie).await.json()["devices"][0]["approved"],
        true
    );

    // The device proves possession of its key and receives a short-lived token.
    let challenge_reply = send(
        &app,
        Call::post("/device/challenge", Some(json!({"id": device_id}))).origin(None),
    )
    .await;
    expect_status(&challenge_reply, 200, "challenge");
    let challenge = challenge_reply.json()["challenge"]
        .as_str()
        .expect("challenge")
        .to_owned();
    let message = format!("astrion-device-v1\n{RELAY_ORIGIN}\n{device_id}\n{challenge}");
    let signature = URL_SAFE_NO_PAD.encode(keypair.sign(message.as_bytes()).as_ref());
    let proof = send(
        &app,
        Call::post(
            "/device/prove",
            Some(json!({"id": device_id, "challenge": challenge, "signature": signature})),
        )
        .origin(None),
    )
    .await;
    expect_status(&proof, 200, "device prove");
    let token = proof.json()["token"]
        .as_str()
        .expect("device token")
        .to_owned();

    let heartbeat = send(
        &app,
        Call::post("/device/heartbeat", Some(json!({"shares": []})))
            .bearer(&token)
            .origin(None),
    )
    .await;
    expect_status(&heartbeat, 200, "heartbeat");
    assert_eq!(heartbeat.json()["id"], device_id);
    assert_eq!(me(&app, &cookie).await.json()["devices"][0]["online"], true);

    // Revocation removes the device and invalidates its live token and challenges.
    let revoked = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/revoke"), None).cookie(&cookie),
    )
    .await;
    expect_status(&revoked, 200, "revoke");
    assert!(
        me(&app, &cookie).await.json()["devices"]
            .as_array()
            .expect("devices")
            .is_empty(),
        "revoked device must disappear from the account"
    );
    let stale_heartbeat = send(
        &app,
        Call::post("/device/heartbeat", Some(json!({"shares": []})))
            .bearer(&token)
            .origin(None),
    )
    .await;
    expect_status(&stale_heartbeat, 403, "heartbeat after revoke");
    let stale_challenge = send(
        &app,
        Call::post("/device/challenge", Some(json!({"id": device_id}))).origin(None),
    )
    .await;
    expect_status(&stale_challenge, 403, "challenge after revoke");
    let stale_approve = send(
        &app,
        Call::post(format!("/api/devices/{device_id}/approve"), None).cookie(&cookie),
    )
    .await;
    expect_status(&stale_approve, 403, "approve after revoke");
}

#[tokio::test]
async fn web_ticket_requires_approved_online_host() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");

    // A pending host cannot open a web ticket.
    let code = enrollment_code(&app, &admin).await;
    let pending = enroll(
        &app,
        &code,
        "pending-host",
        "host",
        &URL_SAFE_NO_PAD.encode([0x11u8; 32]),
    )
    .await;
    expect_status(&pending, 200, "pending host enroll");
    let pending_id = pending.json()["id"].as_str().expect("id").to_owned();
    expect_status(
        &open_ticket(&app, &admin, &pending_id).await,
        403,
        "ticket for pending host",
    );

    // An approved host that never came online cannot open a ticket either.
    let code = enrollment_code(&app, &admin).await;
    let unseen = enroll(
        &app,
        &code,
        "unseen-host",
        "host",
        &URL_SAFE_NO_PAD.encode([0x12u8; 32]),
    )
    .await;
    expect_status(&unseen, 200, "unseen host enroll");
    let unseen_id = unseen.json()["id"].as_str().expect("id").to_owned();
    let approved = send(
        &app,
        Call::post(format!("/api/devices/{unseen_id}/approve"), None).cookie(&admin),
    )
    .await;
    expect_status(&approved, 200, "approve unseen host");
    expect_status(
        &open_ticket(&app, &admin, &unseen_id).await,
        403,
        "ticket for unseen host",
    );

    // An approved, online host gets a relay-origin path URL, never a per-device
    // hostname. The code stays in the fragment so it is not sent by the browser.
    let (host_id, _) = pair_device(&app, &admin, "online-host", "host").await;
    let ticket = open_ticket(&app, &admin, &host_id).await;
    expect_status(&ticket, 200, "ticket for online host");
    let ticket_code = ticket_code(&ticket, &host_id);
    assert_eq!(ticket_code.len(), 43);
    let url = ticket.json()["url"].as_str().expect("ticket url").to_owned();
    assert!(
        url.starts_with(&format!("{RELAY_ORIGIN}/d/{host_id}/.astrion/open#")),
        "ticket URL must stay on the relay origin and device path: {url}"
    );
    assert!(
        !url.contains("d-"),
        "ticket URL must not use a per-device hostname: {url}"
    );

    // Runners are not web hosts even when online.
    let (runner_id, _) = pair_device(&app, &admin, "online-runner", "runner").await;
    expect_status(
        &open_ticket(&app, &admin, &runner_id).await,
        403,
        "ticket for runner",
    );

    // Another account cannot open a ticket for the admin's host.
    let invite_reply = send(
        &app,
        Call::post("/api/invites", Some(json!({}))).cookie(&admin),
    )
    .await;
    expect_status(&invite_reply, 200, "admin invite");
    let invitation = invite_reply.json()["code"]
        .as_str()
        .expect("invite")
        .to_owned();
    let member = session_cookie(
        &signup(&app, "member", Some(&invitation)).await,
        "member signup",
    );
    expect_status(
        &open_ticket(&app, &member, &host_id).await,
        403,
        "foreign ticket",
    );
}

#[tokio::test]
async fn web_ticket_claim_requires_relay_login_origin_and_binds_device() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host_a, _) = pair_device(&app, &admin, "host-a", "host").await;
    let (host_b, _) = pair_device(&app, &admin, "host-b", "host").await;

    let ticket = open_ticket(&app, &admin, &host_a).await;
    expect_status(&ticket, 200, "ticket a");
    let code = ticket_code(&ticket, &host_a);

    // The open page is relay-owned bootstrap HTML. Device-provided HTML runs in
    // the separate opaque frame document, which must carry CSP sandbox.
    let page = send(&app, Call::get(open_route(&host_a))).await;
    expect_status(&page, 200, "open page");
    assert!(
        page.header("content-type")
            .is_some_and(|value| value.starts_with("text/html")),
        "open page content type"
    );
    assert!(
        page.cookie(&device_web_cookie_name(&host_a)).is_none()
            && page.cookie("__Host-astrion_web").is_none(),
        "open page must not mint a device cookie"
    );
    let frame = send(
        &app,
        Call::get("/").header("sec-fetch-dest", "iframe"),
    )
    .await;
    expect_status(&frame, 200, "frame bootstrap");
    let csp = frame
        .header("content-security-policy")
        .expect("frame bootstrap CSP");
    assert!(
        csp.contains("sandbox"),
        "device-provided HTML must be sandboxed on the relay origin: {csp}"
    );
    assert!(
        !page.text().contains(&code),
        "the URL fragment ticket must not be rendered into the HTML"
    );

    // Claim requires an exact relay Origin and the relay login cookie.
    let anonymous = send(
        &app,
        Call::post(claim_route(&host_a), Some(json!({"code": code}))).origin(Some(RELAY_ORIGIN)),
    )
    .await;
    expect_status(&anonymous, 403, "claim without relay login");
    let wrong_origin = send(
        &app,
        Call::post(claim_route(&host_a), Some(json!({"code": code})))
            .cookie(&admin)
            .origin(Some("https://evil.example.test")),
    )
    .await;
    expect_status(&wrong_origin, 403, "claim with foreign Origin");

    // The ticket is bound to host A: host B cannot consume it.
    let wrong_device = claim(&app, &admin, &host_b, &code).await;
    expect_status(&wrong_device, 403, "claim on wrong device");
    assert!(wrong_device.cookie(&device_web_cookie_name(&host_b)).is_none());

    // Host A can claim it once and receives its own device cookie, not the
    // shared legacy name that another device could collide with.
    let claimed = claim(&app, &admin, &host_a, &code).await;
    expect_status(&claimed, 200, "claim on bound device");
    assert_eq!(claimed.json()["resumed"], false);
    assert!(
        claimed.cookie("__Host-astrion_web").is_none(),
        "claim must not set the shared __Host-astrion_web cookie"
    );
    let session = BrowserSession::claim(&admin, &host_a, &claimed, "claim");
    // Claim itself needs neither X-Astrion-View nor X-Astrion-Window: it is the
    // bootstrap that hands the page its view bookmark.

    // The same ticket cannot be claimed twice, even by its owner.
    let replay = claim_with(&app, &admin, &host_a, &code, Some(&session.device_cookie)).await;
    expect_status(&replay, 403, "ticket replay");
    // Authenticated use may renew the existing cookie, but replay must never
    // issue a new device session or rotate its authority.
    assert_eq!(replay.cookie(&device_web_cookie_name(&host_a)).as_deref(), Some(session.device_cookie.as_str()));

    // The device cookie is bound to host A and cannot be replayed on host B.
    expect_status(
        &send(&app, session.read_on(&host_b, "/dashboard")).await,
        403,
        "web session on wrong device",
    );

    // /http still requires the exact view bookmark returned by claim/context.
    expect_status(
        &send(&app, session.read_with_window("not-the-issued-view", "/dashboard")).await,
        403,
        "web session with mismatched window",
    );
    expect_status(
        &send(&app, session.read_without_window("/dashboard")).await,
        403,
        "web session without window",
    );
}

#[tokio::test]
async fn web_round_trip_forwards_request_and_response() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host, token) = pair_device(&app, &admin, "web-host", "host").await;
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "ticket");
    let session = BrowserSession::claim(
        &admin,
        &host,
        &claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await,
        "claim",
    );

    // GET request: the complete Host path travels in the encoded `path` query.
    // Browser cookies and the view header stay at the relay and never reach Host.
    let web_task = {
        let app = app.clone();
        let call = session.read("/api/threads?x=1")
            .header("accept", "application/json")
            .header("x-custom", "drop");
        tokio::spawn(async move { send(&app, call).await })
    };
    let pulled = pull(&app, &token).await;
    expect_status(&pulled, 200, "pull GET");
    let request = pulled.json()["request"].clone();
    let request_id = request["id"].as_str().expect("request id").to_owned();
    assert_eq!(request["method"], "GET");
    assert_eq!(request["path"], "/api/threads?x=1");
    assert!(!request["session"].as_str().unwrap_or_default().is_empty());
    let request_body = URL_SAFE_NO_PAD
        .decode(request["body"].as_str().expect("request body"))
        .expect("base64 request body");
    assert!(request_body.is_empty(), "GET has an empty body");
    let request_headers = request["headers"].as_array().expect("request headers");
    assert!(
        request_headers
            .iter()
            .any(|header| { header[0] == "accept" && header[1] == "application/json" })
    );
    assert!(!request_headers.iter().any(|header| header[0] == "x-custom"));
    assert!(
        !request_headers.iter().any(|header| {
            header[0] == "cookie"
                || header[0] == "authorization"
                || header[0] == "x-astrion-view"
        }),
        "relay credentials must not be forwarded to the Host: {request_headers:?}"
    );

    let reply_body = URL_SAFE_NO_PAD.encode(b"{\"ok\":true}");
    let resolved = done(
        &app,
        &token,
        json!({
            "id": request_id,
            "status": 200,
            "headers": [["content-type", "application/json"], ["x-secret", "drop"]],
            "body": reply_body,
        }),
    )
    .await;
    expect_status(&resolved, 200, "done GET");
    let web_reply = web_task.await.expect("web task");
    expect_status(&web_reply, 200, "web GET response");
    assert_eq!(web_reply.header("content-type"), Some("application/json"));
    assert_eq!(web_reply.header("x-secret"), None);
    assert_eq!(web_reply.text(), "{\"ok\":true}");

    // POST request: method, body and allowed headers round-trip through the Host.
    let web_task = {
        let app = app.clone();
        let call = session
            .mutation("/api/actions", Some(json!({"hello": "world"})))
            .header("x-astrion-workspace-id", "ws-1");
        tokio::spawn(async move { send(&app, call).await })
    };
    let pulled = pull(&app, &token).await;
    expect_status(&pulled, 200, "pull POST");
    let request = pulled.json()["request"].clone();
    let request_id = request["id"].as_str().expect("request id").to_owned();
    assert_eq!(request["method"], "POST");
    assert_eq!(request["path"], "/api/actions");
    let request_body = URL_SAFE_NO_PAD
        .decode(request["body"].as_str().expect("request body"))
        .expect("base64 request body");
    assert_eq!(
        String::from_utf8(request_body).expect("utf-8 request body"),
        r#"{"hello":"world"}"#
    );
    let request_headers = request["headers"].as_array().expect("request headers");
    assert!(
        request_headers
            .iter()
            .any(|header| header[0] == "content-type")
    );
    assert!(
        request_headers
            .iter()
            .any(|header| { header[0] == "x-astrion-workspace-id" && header[1] == "ws-1" })
    );
    let reply_body = URL_SAFE_NO_PAD.encode(b"created");
    let resolved = done(
        &app,
        &token,
        json!({
            "id": request_id,
            "status": 201,
            "headers": [["content-type", "text/plain"], ["location", "/next"]],
            "body": reply_body,
        }),
    )
    .await;
    expect_status(&resolved, 200, "done POST");
    let web_reply = web_task.await.expect("web task");
    expect_status(&web_reply, 201, "web POST response");
    assert_eq!(web_reply.header("content-type"), Some("text/plain"));
    assert_eq!(
        web_reply.header("x-astrion-host-location"),
        Some("/next")
    );
    assert_eq!(web_reply.header("location"), None);
    assert_eq!(web_reply.text(), "created");
}

#[tokio::test]
async fn host_redirects_are_relayed_without_leaking_device_cookies() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host, token) = pair_device(&app, &admin, "redirect-host", "host").await;
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "ticket");
    let session = BrowserSession::claim(
        &admin,
        &host,
        &claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await,
        "claim",
    );

    let web_task = {
        let app = app.clone();
        let call = session.read("/api/redirect");
        tokio::spawn(async move { send(&app, call).await })
    };
    let pulled = pull(&app, &token).await;
    expect_status(&pulled, 200, "pull redirect");
    let request_id = pulled.json()["request"]["id"]
        .as_str()
        .expect("request id")
        .to_owned();
    let resolved = done(
        &app,
        &token,
        json!({
            "id": request_id,
            "status": 302,
            "headers": [
                ["location", "/login?next=1"],
                ["set-cookie", "host_device=leak"],
                ["content-type", "text/html"]
            ],
            "body": URL_SAFE_NO_PAD.encode(b"redirecting"),
        }),
    )
    .await;
    expect_status(&resolved, 200, "done redirect");
    let redirected = web_task.await.expect("web task");
    expect_status(&redirected, 200, "Host 3xx is surfaced as HTTP 200");
    assert_eq!(redirected.header("x-astrion-host-status"), Some("302"));
    assert_eq!(
        redirected.header("x-astrion-host-location"),
        Some("/login?next=1")
    );
    assert_eq!(redirected.header("location"), None);
    assert_eq!(redirected.cookie("host_device"), None);
    assert_eq!(redirected.cookie("__Host-astrion_relay").as_deref(), Some(admin.as_str()));
    assert_eq!(redirected.cookie(&device_web_cookie_name(&host)).as_deref(), Some(session.device_cookie.as_str()));
    for (_, cookie) in redirected.headers.iter().filter(|(name, _)| name == "set-cookie") {
        assert!(cookie.starts_with("__Host-astrion_relay=") || cookie.starts_with(&format!("{}=", device_web_cookie_name(&host))));
        assert!(cookie.contains("Max-Age=2592000"));
    }
    assert_eq!(redirected.text(), "redirecting");
}

#[tokio::test]
async fn web_logout_is_host_gated_and_account_logout_revokes() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host, token) = pair_device(&app, &admin, "logout-host", "host").await;
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "ticket");
    let session = BrowserSession::claim(
        &admin,
        &host,
        &claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await,
        "claim",
    );
    let device_cookie = device_web_cookie_name(&host);

    // CSRF-shaped browser calls are rejected before anything reaches the Host.
    let wrong_origin = session.mutation("/logout", None)
        .origin(Some("https://evil.example.test"));
    expect_status(
        &send(&app, wrong_origin).await,
        403,
        "logout with wrong Origin",
    );
    let cross_site = session.read("/logout")
        .header("sec-fetch-site", "cross-site");
    expect_status(
        &send(&app, cross_site).await,
        403,
        "cross-site GET logout",
    );

    // POST /logout is forwarded to the Host. A Host failure must not revoke.
    let web_task = {
        let app = app.clone();
        let call = session.mutation("/logout", None)
            .header("sec-fetch-site", "same-origin")
            .header("x-csrf-token", "csrf-rejected");
        tokio::spawn(async move { send(&app, call).await })
    };
    let pulled = pull(&app, &token).await;
    expect_status(&pulled, 200, "pull failed logout");
    let request = pulled.json()["request"].clone();
    let request_id = request["id"].as_str().expect("request id").to_owned();
    let handle = request["session"]
        .as_str()
        .expect("web session handle")
        .to_owned();
    assert_eq!(request["method"], "POST");
    assert_eq!(request["path"], "/logout");
    assert!(
        request["headers"]
            .as_array()
            .expect("headers")
            .iter()
            .any(|header| { header[0] == "x-csrf-token" && header[1] == "csrf-rejected" })
    );
    let resolved = done(
        &app,
        &token,
        json!({
            "id": request_id,
            "status": 403,
            "headers": [],
            "body": URL_SAFE_NO_PAD.encode(b"csrf rejected"),
        }),
    )
    .await;
    expect_status(&resolved, 200, "done failed logout");
    let rejected = web_task.await.expect("web task");
    expect_status(&rejected, 403, "host-rejected logout");
    assert_eq!(rejected.text(), "csrf rejected");
    assert!(
        !clears_cookie(&rejected, &device_cookie),
        "a failed Host logout must keep the device cookie"
    );

    // The same cookie stays valid and keeps its web handle after Host rejection.
    let after_reject =
        web_session_handle(&app, &token, &session, "/api/private").await;
    assert_eq!(
        after_reject, handle,
        "failed logout must preserve the handle"
    );

    // A successful POST logout returns 200 JSON and clears this device cookie.
    let web_task = {
        let app = app.clone();
        let call = session.mutation("/logout", None)
            .header("sec-fetch-site", "same-origin")
            .header("x-csrf-token", "csrf-accepted");
        tokio::spawn(async move { send(&app, call).await })
    };
    let pulled = pull(&app, &token).await;
    expect_status(&pulled, 200, "pull successful logout");
    let request_id = pulled.json()["request"]["id"]
        .as_str()
        .expect("request id")
        .to_owned();
    let resolved = done(
        &app,
        &token,
        json!({
            "id": request_id,
            "status": 200,
            "headers": [["content-type", "application/json"]],
            "body": URL_SAFE_NO_PAD.encode(b"{}"),
        }),
    )
    .await;
    expect_status(&resolved, 200, "done successful logout");
    let logged_out = web_task.await.expect("web task");
    expect_status(&logged_out, 200, "POST web logout");
    assert_eq!(logged_out.json()["success"], true);
    assert!(
        clears_cookie(&logged_out, &device_cookie),
        "successful POST logout must clear the device cookie"
    );
    expect_status(
        &send(&app, session.read("/api/private")).await,
        403,
        "web session after POST logout",
    );

    // GET /logout is also forwarded; Host success exits this device page.
    expect_status(&heartbeat(&app, &token).await, 200, "refresh online");
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "GET logout ticket");
    let session = BrowserSession::claim(
        &admin,
        &host,
        &claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await,
        "GET logout claim",
    );
    let web_task = {
        let app = app.clone();
        let call = session.read("/logout")
            .header("sec-fetch-site", "none")
            .header("referer", &format!("{RELAY_ORIGIN}/settings"));
        tokio::spawn(async move { send(&app, call).await })
    };
    let pulled = pull(&app, &token).await;
    expect_status(&pulled, 200, "pull GET logout");
    let request = pulled.json()["request"].clone();
    let request_id = request["id"].as_str().expect("request id").to_owned();
    assert_eq!(request["method"], "GET");
    assert_eq!(request["path"], "/logout");
    let resolved = done(
        &app,
        &token,
        json!({
            "id": request_id,
            "status": 200,
            "headers": [],
            "body": "",
        }),
    )
    .await;
    expect_status(&resolved, 200, "done GET logout");
    let redirected = web_task.await.expect("web task");
    expect_status(&redirected, 200, "GET web logout");
    assert_eq!(redirected.header("x-astrion-exit"), Some("1"));
    assert_eq!(redirected.json()["success"], true);
    assert!(
        clears_cookie(&redirected, &device_cookie),
        "successful GET logout must clear the device cookie"
    );
    expect_status(
        &send(&app, session.read("/api/private")).await,
        403,
        "web session after GET logout",
    );

    // Relay account logout still revokes a derived web session immediately.
    expect_status(
        &heartbeat(&app, &token).await,
        200,
        "refresh before account logout",
    );
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "account logout ticket");
    let session = BrowserSession::claim(
        &admin,
        &host,
        &claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await,
        "account logout claim",
    );
    let account_logout = send(&app, Call::post("/api/account/logout", None).cookie(&admin)).await;
    expect_status(&account_logout, 200, "account logout");
    expect_status(
        &send(&app, session.read("/api/private")).await,
        403,
        "web session after account logout",
    );
    expect_status(&me(&app, &admin).await, 401, "relay session after logout");
}

#[tokio::test]
async fn same_account_hosts_do_not_share_web_jobs() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host_a, token_a) = pair_device(&app, &admin, "host-a", "host").await;
    let (host_b, token_b) = pair_device(&app, &admin, "host-b", "host").await;
    let ticket_a = open_ticket(&app, &admin, &host_a).await;
    expect_status(&ticket_a, 200, "ticket a");
    let session_a = BrowserSession::claim(
        &admin,
        &host_a,
        &claim(&app, &admin, &host_a, &ticket_code(&ticket_a, &host_a)).await,
        "claim a",
    );
    let ticket_b = open_ticket(&app, &admin, &host_b).await;
    expect_status(&ticket_b, 200, "ticket b");
    let session_b = BrowserSession::claim(
        &admin,
        &host_b,
        &claim(&app, &admin, &host_b, &ticket_code(&ticket_b, &host_b)).await,
        "claim b",
    );

    // Neither host may use the other host's web session.
    expect_status(
        &send(&app, session_a.read_on(&host_b, "/dashboard")).await,
        403,
        "web session a on host b",
    );
    expect_status(
        &send(&app, session_b.read_on(&host_a, "/dashboard")).await,
        403,
        "web session b on host a",
    );

    // A job queued for host A must not be pullable or answerable by host B.
    let web_task = {
        let app = app.clone();
        let call = session_a.read("/api/private");
        tokio::spawn(async move { send(&app, call).await })
    };
    let b_poll = pull(&app, &token_b).await;
    expect_status(&b_poll, 200, "host b pull");
    assert!(
        b_poll.json()["request"].is_null(),
        "host b must not receive host a's request"
    );

    let a_poll = pull(&app, &token_a).await;
    expect_status(&a_poll, 200, "host a pull");
    let request = a_poll.json()["request"].clone();
    let request_id = request["id"].as_str().expect("request id").to_owned();
    assert_eq!(request["path"], "/api/private");

    let hijack = done(
        &app,
        &token_b,
        json!({
            "id": request_id,
            "status": 200,
            "headers": [],
            "body": URL_SAFE_NO_PAD.encode(b"hijacked"),
        }),
    )
    .await;
    expect_status(&hijack, 403, "foreign done");

    let resolved = done(
        &app,
        &token_a,
        json!({
            "id": request_id,
            "status": 200,
            "headers": [["content-type", "text/plain"]],
            "body": URL_SAFE_NO_PAD.encode(b"secret"),
        }),
    )
    .await;
    expect_status(&resolved, 200, "owner done");
    let web_reply = web_task.await.expect("web task");
    expect_status(&web_reply, 200, "isolated web response");
    assert_eq!(web_reply.text(), "secret");
}

#[tokio::test]
async fn revoking_device_invalidates_web_ticket_and_session() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host, token) = pair_device(&app, &admin, "revoked-host", "host").await;
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "ticket");
    let session = BrowserSession::claim(
        &admin,
        &host,
        &claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await,
        "claim",
    );
    let pending_ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&pending_ticket, 200, "pending ticket");
    let pending_code = ticket_code(&pending_ticket, &host);

    let revoked = send(
        &app,
        Call::post(format!("/api/devices/{host}/revoke"), None).cookie(&admin),
    )
    .await;
    expect_status(&revoked, 200, "revoke host");

    // The web session, unclaimed ticket and device credentials all die together.
    expect_status(
        &send(&app, session.read("/api/private")).await,
        403,
        "web session after revoke",
    );
    expect_status(
        &claim(&app, &admin, &host, &pending_code).await,
        403,
        "ticket after revoke",
    );
    expect_status(&pull(&app, &token).await, 403, "pull after revoke");
    expect_status(
        &heartbeat(&app, &token).await,
        403,
        "heartbeat after revoke",
    );
    expect_status(
        &open_ticket(&app, &admin, &host).await,
        403,
        "new ticket after revoke",
    );
    assert!(
        me(&app, &admin).await.json()["devices"]
            .as_array()
            .expect("devices")
            .is_empty()
    );
}

#[tokio::test]
async fn web_ticket_reissue_rotates_cookie_for_same_relay_login() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host, token) = pair_device(&app, &admin, "rotate-host", "host").await;

    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "first ticket");
    let first = claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await;
    expect_status(&first, 200, "first claim");
    assert_eq!(first.json()["resumed"], false);
    let first_session = BrowserSession::claim(&admin, &host, &first, "first claim");
    let first_cookie = first_session.device_cookie.clone();
    let first_handle = web_session_handle(&app, &token, &first_session, "/first").await;

    // A fresh ticket from the same Relay login rotates the device cookie in place.
    expect_status(&heartbeat(&app, &token).await, 200, "refresh online");
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "second ticket");
    let resumed = claim_with(
        &app,
        &admin,
        &host,
        &ticket_code(&ticket, &host),
        Some(&first_cookie),
    )
    .await;
    expect_status(&resumed, 200, "resumed claim");
    assert_eq!(resumed.json()["resumed"], true);
    let resumed_session = BrowserSession::claim(&admin, &host, &resumed, "resumed claim");
    let second_cookie = resumed_session.device_cookie.clone();
    assert_ne!(
        second_cookie, first_cookie,
        "reissuing a ticket must rotate the device cookie"
    );

    // The rotated-out cookie is dead, but the web handle is the same browser session.
    expect_status(
        &send(&app, first_session.read_with_cookie(&first_cookie, "/stale")).await,
        403,
        "rotated-out cookie",
    );
    let second_handle =
        web_session_handle(&app, &token, &resumed_session, "/second").await;
    assert_eq!(
        second_handle, first_handle,
        "same login must keep the web handle"
    );

    // A ticket from another Relay login does not reuse this browser's session.
    let other_login = session_cookie(
        &login_with(&app, "admin", PASSWORD).await,
        "second relay login",
    );
    expect_status(
        &heartbeat(&app, &token).await,
        200,
        "refresh for second login",
    );
    let ticket = open_ticket(&app, &other_login, &host).await;
    expect_status(&ticket, 200, "other-login ticket");
    let separate = claim_with(
        &app,
        &other_login,
        &host,
        &ticket_code(&ticket, &host),
        Some(&second_cookie),
    )
    .await;
    expect_status(&separate, 200, "other-login claim");
    assert_eq!(
        separate.json()["resumed"],
        false,
        "a different Relay login must not reuse the web handle"
    );
    let separate_session =
        BrowserSession::claim(&other_login, &host, &separate, "other-login claim");
    let third_cookie = separate_session.device_cookie.clone();
    assert_ne!(third_cookie, second_cookie);
    let third_handle = web_session_handle(&app, &token, &separate_session, "/third").await;
    assert_ne!(
        third_handle, first_handle,
        "different Relay logins get different web handles"
    );

    // The first login's rotated cookie remains valid and keeps its original handle.
    let still_first =
        web_session_handle(&app, &token, &resumed_session, "/fourth").await;
    assert_eq!(still_first, first_handle);
}

#[tokio::test]
async fn device_pages_are_sandboxed_and_never_served_as_account_pages() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host, _) = pair_device(&app, &admin, "sandbox-host", "host").await;
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "ticket");
    let code = ticket_code(&ticket, &host);

    let open = send(&app, Call::get(open_route(&host))).await;
    expect_status(&open, 200, "device open page");
    assert!(
        !open.text().contains(&code),
        "the ticket code is fragment-only and must not be rendered"
    );

    // Device HTML is mounted in an opaque iframe; the frame bootstrap is the
    // document that must carry CSP sandbox.
    let frame = send(
        &app,
        Call::get("/").header("sec-fetch-dest", "iframe"),
    )
    .await;
    expect_status(&frame, 200, "device frame bootstrap");
    let csp = frame
        .header("content-security-policy")
        .expect("device frame bootstrap CSP");
    assert!(
        csp.contains("sandbox"),
        "device-provided HTML must carry CSP sandbox: {csp}"
    );

    // Context requires both cookies and the view marker, but not X-Astrion-Window:
    // it is what hands the page the bookmark that /http must echo back.
    let claimed = claim(&app, &admin, &host, &code).await;
    expect_status(&claimed, 200, "sandbox claim");
    let session = BrowserSession::claim(&admin, &host, &claimed, "sandbox claim");
    let context = send(
        &app,
        Call::get(context_route(&host))
            .cookie(&session.cookies())
            .header("x-astrion-view", "1"),
    )
    .await;
    expect_status(&context, 200, "context without window");
    assert_eq!(
        claim_view(&context, "context view"),
        session.view,
        "context must return the same view bookmark handed out by claim"
    );

    // The relay account surface is not a device page. A device cannot obtain the
    // relay account page by asking the broker for a `/account` Host path.
    let context = send(&app, Call::get(context_route(&host))).await;
    expect_client_error(&context, "device context without relay login");

    // The outer document is Relay-owned viewer bootstrap; without a relay
    // session it must not carry device authority or the ticket code.
    let unframed = send(&app, Call::get(outer_route(&host))).await;
    expect_status(&unframed, 200, "outer viewer bootstrap");
    assert!(
        unframed
            .header("content-type")
            .is_some_and(|value| value.starts_with("text/html")),
        "outer viewer content type"
    );
    assert!(
        !unframed.text().contains(&code),
        "outer viewer must not render the ticket code"
    );
}

// Keep the static-asset burst regressions independent from the main contract
// cases while reusing this file's in-process Relay/Host fixtures.
#[path = "../2026-12-02_AstrionRemote_03/static_asset_burst.rs"]
mod static_asset_burst;

#[tokio::test]
async fn pending_workspace_requests_expire_on_withdrawal_or_source_revocation() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (source, source_token) = pair_device(&app, &admin, "controller", "host").await;
    let (target, target_token) = pair_device(&app, &admin, "project", "host").await;
    let share = "11111111-1111-4111-8111-111111111111";
    let shares = json!([{"id":share,"name":"project"}]);
    for revoke_device in [false, true] {
        let offered = heartbeat_with_shares(&app, &target_token, shares.clone()).await;
        expect_status(&offered, 200, "publish the test workspace");
        let nonce = uuid::Uuid::new_v4().to_string();
        let call = Call::post("/device/workspace/verify", Some(json!({
            "source":source,"device":target,"share":share,"nonce":nonce
        }))).bearer(&source_token).origin(None);
        let relay = app.clone();
        let waiting = tokio::spawn(async move { send(&relay, call).await });
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                let tick = heartbeat_with_shares(&app, &target_token, shares.clone()).await;
                expect_status(&tick, 200, "target heartbeat");
                if tick.json()["verify"][0]["nonce"] == nonce { break; }
                tokio::task::yield_now().await;
            }
        }).await.expect("challenge must be pending before access is withdrawn");
        let current = if revoke_device {
            let revoke = send(&app, Call::post(format!("/api/devices/{source}/revoke"), None).cookie(&admin)).await;
            expect_status(&revoke, 200, "revoke the controller device");
            shares.clone()
        } else {
            json!([])
        };
        let tick = heartbeat_with_shares(&app, &target_token, current).await;
        expect_status(&tick, 200, "heartbeat after withdrawal");
        assert!(tick.json().get("verify").is_none());
        let rejected = tokio::time::timeout(std::time::Duration::from_secs(3), waiting).await
            .expect("discarded challenge must release its waiter").unwrap();
        expect_status(&rejected, 403, "in-flight request denied");
    }
}

#[path = "../2026-12-06_RemoteWindowsVerification/relay_burst.rs"]
mod workspace_burst_regressions;
