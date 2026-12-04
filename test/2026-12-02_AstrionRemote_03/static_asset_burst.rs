//! Regression coverage for the Relay -> Host browser bridge's bounded queueing
//! of empty-body static asset requests.
//!
//! The fixture is entirely in-process: a synthetic SQLite registry, a synthetic
//! paired Host, and `tower::oneshot` requests against the real Relay router.
//! The Host is driven manually through the normal pull/done endpoints so the
//! queue can fill before it starts to drain slowly.

use super::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{sleep, timeout};

/// Production saw more than twenty concurrent module/CSS GETs. Keep the burst
/// comfortably above the old per-device queue cap and above the number of Host
/// workers, while remaining a small deterministic regression.
const BURST_ASSETS: usize = 40;
/// The per-device transfer slots in the fixed capacity implementation. Filling
/// all four is what makes a subsequent asset genuinely wait for a transfer
/// permit instead of merely waiting in the already-dispatched broker queue.
const TRANSFER_SLOTS: usize = 4;

/// Creates a normal relay account, a paired Host, one claimed browser session,
/// and the static asset path handed to that session's opaque frame.
async fn browser_fixture() -> (Router, String, String, String, BrowserSession, String) {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "admin signup");
    let (host, token) = pair_device(&app, &admin, "asset-burst-host", "host").await;
    let ticket = open_ticket(&app, &admin, &host).await;
    expect_status(&ticket, 200, "asset burst ticket");
    let session = BrowserSession::claim(
        &admin,
        &host,
        &claim(&app, &admin, &host, &ticket_code(&ticket, &host)).await,
        "asset burst claim",
    );
    let context = send(
        &app,
        Call::get(context_route(&host))
            .cookie(&session.cookies())
            .header("x-astrion-view", "1"),
    )
    .await;
    expect_status(&context, 200, "asset burst context");
    let assets = context.json()["assets"]
        .as_str()
        .expect("context assets path")
        .to_owned();
    (app, admin, host, token, session, assets)
}

/// Distinct bytes for every generated module/stylesheet. The asset route must
/// pass them through unchanged while rewriting only root-relative imports.
fn expected_asset(index: usize) -> (&'static str, Vec<u8>) {
    if index % 2 == 0 {
        (
            "text/javascript",
            format!("export const asset = \"burst-{index:02}\";\n").into_bytes(),
        )
    } else {
        (
            "text/css",
            format!("/* burst-{index:02} */\nbody {{ color: #000; }}\n").into_bytes(),
        )
    }
}

/// Maps a Host request path back to the exact generated asset bytes.
fn synthetic_asset_content(path: &str) -> Option<(&'static str, Vec<u8>)> {
    let name = path.rsplit('/').next()?;
    if name == "control.js" {
        return Some((
            "text/javascript",
            b"export const control = true;\n".to_vec(),
        ));
    }
    let stem = name.strip_prefix("burst-")?;
    let index = stem.split('.').next()?.parse().ok()?;
    Some(expected_asset(index))
}

fn spawn_asset(app: &Router, path: String) -> JoinHandle<Reply> {
    let app = app.clone();
    tokio::spawn(
        async move { send(&app, Call::get(path).header("sec-fetch-dest", "script")).await },
    )
}

/// The synthetic Host answers every path in the normal HTTP shape. Generated
/// JS/CSS bodies are non-empty and unique, while the *request* body stays empty.
fn synthetic_host_reply(request: &Value) -> Value {
    let path = request["path"].as_str().unwrap_or_default();
    let (content_type, body) = if path == "/" {
        (
            "text/html",
            b"<html><body>synthetic host page</body></html>".to_vec(),
        )
    } else if path == "/api/health" {
        ("application/json", b"{\"ok\":true}".to_vec())
    } else if path == "/logout" {
        ("application/json", b"{\"success\":true}".to_vec())
    } else if let Some((mime, body)) = synthetic_asset_content(path) {
        (mime, body)
    } else if path.ends_with(".css") {
        ("text/css", b"body { color: #000; }".to_vec())
    } else {
        ("text/javascript", b"export const asset = true;\n".to_vec())
    };
    let id = request["id"].as_str().expect("Host request id").to_owned();
    json!({
        "id": id,
        "status": 200,
        "headers": [["content-type", content_type]],
        "body": URL_SAFE_NO_PAD.encode(body),
    })
}

/// Drains queued browser jobs one at a time with a small delay. The outer
/// timeout is only for the final empty long-poll; it also keeps a broken queue
/// from hanging the test for the full ten-second `pull` deadline.
async fn drain_host_jobs(app: &Router, token: &str, expected: usize) -> Vec<String> {
    let mut paths = Vec::new();
    loop {
        let pulled = match timeout(Duration::from_millis(1200), pull(app, token)).await {
            Ok(reply) => reply,
            Err(_) => break,
        };
        expect_status(&pulled, 200, "asset burst pull");
        let request = pulled.json()["request"].clone();
        if request.is_null() {
            break;
        }
        let path = request["path"]
            .as_str()
            .expect("Host request path")
            .to_owned();
        paths.push(path);
        expect_status(
            &done(app, token, synthetic_host_reply(&request)).await,
            200,
            "asset burst done",
        );
        sleep(Duration::from_millis(8)).await;
        assert!(
            paths.len() <= expected,
            "Host received more than the {expected} queued requests: {paths:?}"
        );
    }
    paths
}

/// Fills all four per-device asset transfer slots with blocker requests and
/// pulls their jobs without answering them. The blockers therefore keep the
/// transfer permits held while their browser-side waiters remain alive.
async fn occupy_asset_transfers(
    app: &Router,
    token: &str,
    assets: &str,
) -> (Vec<JoinHandle<Reply>>, Vec<Value>) {
    let mut blockers = Vec::new();
    for index in 0..TRANSFER_SLOTS {
        blockers.push(spawn_asset(
            app,
            format!("{assets}dist/assets/slot-{index}.js"),
        ));
    }
    let mut held = Vec::new();
    for index in 0..TRANSFER_SLOTS {
        let pulled = timeout(Duration::from_secs(2), pull(app, token))
            .await
            .unwrap_or_else(|_| panic!("blocker {index} did not reach the Host"));
        expect_status(&pulled, 200, "blocker pull");
        let request = pulled.json()["request"].clone();
        assert!(
            !request.is_null(),
            "blocker {index} was not delivered to the Host"
        );
        let path = request["path"].as_str().expect("blocker Host request path");
        assert!(
            path.starts_with("/static/dist/assets/slot-"),
            "unexpected blocker path: {path}"
        );
        held.push(request);
    }
    (blockers, held)
}

async fn release_held_assets(app: &Router, token: &str, held: Vec<Value>) {
    for request in held {
        expect_status(
            &done(app, token, synthetic_host_reply(&request)).await,
            200,
            "release held asset",
        );
    }
}

/// Asserts that no host job is available for a short observation window. A
/// queued or dispatched request would make `pull` return it immediately.
async fn assert_no_host_job(app: &Router, token: &str, context: &str) {
    if let Ok(pulled) = timeout(Duration::from_millis(300), pull(app, token)).await {
        expect_status(&pulled, 200, context);
        let request = pulled.json()["request"].clone();
        assert!(
            request.is_null(),
            "{context}: unexpected Host job {request}"
        );
    }
}

/// Forty distinct module/CSS GETs are issued as one burst. The Host is allowed
/// to claim and answer them slowly. A normal Host page and a normal Host API
/// are issued while the burst is queued; both must complete before the last
/// static resource, proving they are not starved by the asset backlog.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn static_asset_burst_is_queued_and_served_without_blocking_normal_requests() {
    timeout(Duration::from_secs(180), async {
        let (app, admin, host, token, session, assets) = browser_fixture().await;
        let completed = Arc::new(Mutex::new(Vec::new()));

        let mut jobs = JoinSet::new();
        for index in 0..BURST_ASSETS {
            let app = app.clone();
            let extension = if index % 2 == 0 { "js" } else { "css" };
            let path = format!("{assets}dist/assets/burst-{index:02}.{extension}");
            let dest = if extension == "js" { "script" } else { "style" };
            let label = format!("asset {index:02}");
            let expected = expected_asset(index);
            let completed = completed.clone();
            jobs.spawn(async move {
                let reply = send(&app, Call::get(path).header("sec-fetch-dest", dest)).await;
                completed.lock().unwrap().push(label.clone());
                (label, reply, Some(expected))
            });
        }

        // Let all forty empty-body GETs reach the broker before the Host starts
        // pulling. This is the condition that produced the production 429s.
        sleep(Duration::from_millis(100)).await;

        let page_label = "page /".to_owned();
        let page_app = app.clone();
        let page = session.read("/");
        let page_completed = completed.clone();
        jobs.spawn(async move {
            let reply = send(&page_app, page).await;
            page_completed.lock().unwrap().push(page_label.clone());
            (page_label, reply, None)
        });

        let api_label = "api /api/health".to_owned();
        let api_app = app.clone();
        let api = session.read("/api/health");
        let api_completed = completed.clone();
        jobs.spawn(async move {
            let reply = send(&api_app, api).await;
            api_completed.lock().unwrap().push(api_label.clone());
            (api_label, reply, None)
        });

        // Relay-local requests do not use the broker at all and must remain
        // available while the asset queue is occupied.
        expect_status(&me(&app, &admin).await, 200, "me during asset burst");
        let context = send(
            &app,
            Call::get(context_route(&host))
                .cookie(&session.cookies())
                .header("x-astrion-view", "1"),
        )
        .await;
        expect_status(&context, 200, "context during asset burst");

        sleep(Duration::from_millis(100)).await;
        let expected_jobs = BURST_ASSETS + 2;
        let drained = drain_host_jobs(&app, &token, expected_jobs).await;
        assert_eq!(
            drained.len(),
            expected_jobs,
            "Host must receive every queued asset, the normal page and the API; got {drained:?}"
        );
        assert!(
            drained.iter().any(|path| path == "/"),
            "the normal page request must reach the Host: {drained:?}"
        );
        assert!(
            drained.iter().any(|path| path == "/api/health"),
            "the normal Host API request must reach the Host: {drained:?}"
        );
        assert_eq!(
            drained
                .iter()
                .filter(|path| path.ends_with(".js") || path.ends_with(".css"))
                .count(),
            BURST_ASSETS,
            "each distinct JS/CSS asset must reach the Host exactly once: {drained:?}"
        );

        let mut results = Vec::new();
        while let Some(joined) = jobs.join_next().await {
            results.push(joined.expect("asset burst task panicked"));
        }
        assert_eq!(
            results.len(),
            expected_jobs,
            "all burst requests, the page and the API must complete"
        );
        for (label, reply, expected) in results {
            expect_status(&reply, 200, &label);
            if let Some((mime, body)) = expected {
                assert_eq!(
                    reply.header("content-type"),
                    Some(mime),
                    "{label} must keep its generated MIME type"
                );
                assert_eq!(
                    reply.body, body,
                    "{label} must return the exact generated bytes"
                );
                assert_eq!(
                    reply.header("access-control-allow-origin"),
                    Some("*"),
                    "{label} must keep the cross-origin asset response header"
                );
            } else if label == "page /" {
                assert_eq!(
                    reply.text(),
                    "<html><body>synthetic host page</body></html>"
                );
            } else if label == "api /api/health" {
                assert_eq!(reply.header("content-type"), Some("application/json"));
                assert_eq!(reply.text(), "{\"ok\":true}");
            }
        }

        let completed = completed.lock().unwrap().clone();
        assert_eq!(completed.len(), expected_jobs);
        let last_asset = completed
            .iter()
            .rposition(|label| label.starts_with("asset "))
            .expect("at least one asset completion");
        for label in ["page /", "api /api/health"] {
            let position = completed
                .iter()
                .position(|value| value == label)
                .unwrap_or_else(|| panic!("{label} did not complete; order={completed:?}"));
            assert!(
                position < last_asset,
                "{label} completed after the last static resource; order={completed:?}"
            );
        }
    })
    .await
    .expect("static asset burst regression timed out");
}

/// Cancels an asset that is genuinely waiting for one of the four transfer
/// permits, not merely an old already-dispatched queue entry. The Host must
/// never receive it, including after the blockers release their permits.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelled_waiting_static_asset_is_not_delivered() {
    timeout(Duration::from_secs(180), async {
        let (app, _admin, _host, token, _session, assets) = browser_fixture().await;
        let (blockers, held) = occupy_asset_transfers(&app, &token, &assets).await;

        let cancelled = spawn_asset(&app, format!("{assets}dist/assets/cancelled.js"));
        sleep(Duration::from_millis(150)).await;
        assert_no_host_job(
            &app,
            &token,
            "cancelled target while all transfer slots are held",
        )
        .await;

        cancelled.abort();
        let _ = cancelled.await;
        release_held_assets(&app, &token, held).await;
        for blocker in blockers {
            expect_status(
                &blocker.await.expect("blocker asset task"),
                200,
                "blocker asset response",
            );
        }
        assert_no_host_job(
            &app,
            &token,
            "cancelled target after transfer slots are released",
        )
        .await;
    })
    .await
    .expect("cancelled waiting asset regression timed out");
}

/// Revokes the relay login behind an asset that is genuinely waiting for one of
/// the four transfer permits. Releasing the permits afterwards must not
/// dispatch the revoked asset to the Host.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn revoked_waiting_static_asset_is_not_delivered() {
    timeout(Duration::from_secs(180), async {
        let (app, admin, _host, token, _session, assets) = browser_fixture().await;
        let (blockers, held) = occupy_asset_transfers(&app, &token, &assets).await;

        let revoked = spawn_asset(&app, format!("{assets}dist/assets/revoked.js"));
        sleep(Duration::from_millis(150)).await;
        assert_no_host_job(
            &app,
            &token,
            "revoked target while all transfer slots are held",
        )
        .await;

        let logged_out = send(&app, Call::post("/api/account/logout", None).cookie(&admin)).await;
        expect_status(&logged_out, 200, "account logout while asset is waiting");
        revoked.abort();
        let _ = revoked.await;
        release_held_assets(&app, &token, held).await;
        for blocker in blockers {
            let _ = blocker.await;
        }
        assert_no_host_job(
            &app,
            &token,
            "revoked target after transfer slots are released",
        )
        .await;
    })
    .await
    .expect("revoked waiting asset regression timed out");
}
