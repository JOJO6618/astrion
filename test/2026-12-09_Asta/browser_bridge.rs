use super::*;
use axum::{Router, routing::post, response::IntoResponse};
use std::sync::Arc;
use tokio::sync::Notify;

async fn fixture(mode: &'static str) -> (BrowserBridge, Arc<Notify>, tokio::sync::mpsc::UnboundedReceiver<Value>, tokio::task::JoinHandle<()>) {
    let (send, receive) = tokio::sync::mpsc::unbounded_channel();
    let started = Arc::new(Notify::new());
    let app = Router::new()
        .route("/browser/call", post({ let started=started.clone(); move || { let started=started.clone(); async move {
            started.notify_one();
            match mode {
                "stall" => { std::future::pending::<()>().await; unreachable!() },
                "http" => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "fixture").into_response(),
                "invalid" => (axum::http::StatusCode::OK, "invalid-json").into_response(),
                _ => axum::Json(json!({"success":true})).into_response(),
            }
        } }}))
        .route("/browser/cancel", post(move |axum::Json(body):axum::Json<Value>| { let send=send.clone(); async move {
            send.send(body).unwrap(); axum::Json(json!({"success":true}))
        }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bridge=DesktopBrowser{client:reqwest::Client::builder().no_proxy().build().unwrap(),port:listener.local_addr().unwrap().port(),token:HeaderValue::from_static("synthetic-test-token")};
    let server=tokio::spawn(async move { axum::serve(listener,app).await.unwrap(); });
    (BrowserBridge::Electron(bridge),started,receive,server)
}

#[tokio::test]
async fn asta_browser_dropped_call_cancels_exact_bridge_identity() {
    let (bridge,started,mut canceled,server)=fixture("stall").await;
    let caller=tokio::spawn(async move { bridge.call_guarded(&json!({"call_id":"dropped-call"}),Duration::from_secs(5)).await });
    tokio::time::timeout(Duration::from_secs(2),started.notified()).await.unwrap();
    caller.abort(); let _=caller.await;
    let body=tokio::time::timeout(Duration::from_secs(2),canceled.recv()).await.unwrap().unwrap();
    assert_eq!(body["call_id"],"dropped-call"); server.abort();
}

#[tokio::test]
async fn asta_browser_bridge_errors_cancel_but_success_does_not() {
    for mode in ["http","invalid","success"] {
        let (bridge,_,mut canceled,server)=fixture(mode).await;
        let result=bridge.call_guarded(&json!({"call_id":mode}),Duration::from_secs(2)).await;
        if mode=="success" {
            assert_eq!(result.unwrap()["success"],true);
            assert!(tokio::time::timeout(Duration::from_millis(40),canceled.recv()).await.is_err());
        } else {
            assert!(result.is_err());
            assert_eq!(tokio::time::timeout(Duration::from_secs(2),canceled.recv()).await.unwrap().unwrap()["call_id"],mode);
        }
        server.abort();
    }
}
