use super::*;
use crate::model::retry::TurnRetries;
use axum::{Router, extract::ConnectInfo, routing::get};
use std::net::SocketAddr;

#[tokio::test]
async fn proxy_pool_reuses_tcp_and_invalidates_on_route_change() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let app = Router::new().route(
        "/",
        get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move { peer.to_string() }),
    );
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap()
    });
    let mut pool = Pool::default();
    let timeout = Duration::from_secs(10);
    let (first, trace) = pool
        .checkout("fixture".into(), false, None, timeout)
        .unwrap();
    assert!(!trace.client_cached);
    let peer = first.get(&url).send().await.unwrap().text().await.unwrap();
    let (_, quota) = pool
        .checkout("fixture".into(), false, None, Duration::from_secs(5))
        .unwrap();
    assert!(!quota.client_cached);
    let (second, trace) = pool
        .checkout("fixture".into(), false, None, timeout)
        .unwrap();
    assert!(trace.client_cached);
    assert_eq!(
        second.get(&url).send().await.unwrap().text().await.unwrap(),
        peer
    );
    for endpoint in ["localhost:7897", "localhost:7898"] {
        let (changed, trace) = pool
            .checkout("fixture".into(), true, net::manual_proxy(endpoint), timeout)
            .unwrap();
        assert!(!trace.client_cached);
        assert_eq!(trace.source, "configured");
        // Loopback always bypasses manual proxies, even with the switch on.
        assert_ne!(
            changed
                .get(&url)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
            peer
        );
    }
    let (_, off) = pool
        .checkout("fixture".into(), false, None, timeout)
        .unwrap();
    assert!(!off.client_cached);
    assert_eq!(off.source, "off");
    server.abort();
}

#[test]
fn proxy_retry_only_accelerates_connect_errors() {
    let mut retries = TurnRetries::default();
    let error = "request_error: connect: tls handshake eof";
    for (i, ms) in [500, 1000, 2000, 4000, 8000, 10000, 10000, 10000, 10000]
        .into_iter()
        .enumerate()
    {
        let attempt = retries.attempt(i as u16 + 1, true);
        let next = retries.next(&attempt, error).unwrap();
        assert_eq!(next.delay, Duration::from_millis(ms));
        assert_eq!(
            next.error_event(error)["retry_in"].as_f64(),
            Some(ms as f64 / 1000.)
        );
    }
    assert!(retries.next(&retries.attempt(10, true), error).is_none());
    for sent in [
        "request_error: request: connection error | close_notify",
        "Responses stream read failed: timeout",
    ] {
        let mut retries = TurnRetries::default();
        assert_eq!(
            retries.next(&retries.attempt(1, true), sent).unwrap().delay,
            Duration::from_secs(10)
        );
    }
}

#[test]
fn proxy_diagnostics_do_not_copy_urls_or_content() {
    let trace = Trace {
        source: "env",
        client_cached: true,
    };
    let event = trace.event(
        "connect",
        Duration::from_millis(17),
        None,
        Some("TLS handshake EOF http://user:secret@example.invalid/private"),
    );
    assert_eq!(event["failure"], "tls handshake eof");
    assert_eq!(event["elapsed_ms"], 17);
    assert!(!event.to_string().contains("secret"));
    assert!(!event.to_string().contains("private"));
}

#[tokio::test]
async fn proxy_forwarder_receives_only_enabled_requests() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = net::manual_proxy(&listener.local_addr().unwrap().to_string()).unwrap();
    let server = tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 1024];
        let n = socket.read(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"GET http://codex.invalid/test HTTP/1.1"));
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await
            .unwrap();
    });
    let mut pool = Pool::default();
    let timeout = Duration::from_secs(2);
    let (client, _) = pool
        .checkout("forward".into(), true, Some(proxy), timeout)
        .unwrap();
    assert_eq!(
        client
            .get("http://codex.invalid/test")
            .timeout(timeout)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap(),
        "ok"
    );
    server.await.unwrap();
    let (direct, trace) = pool
        .checkout("forward".into(), false, None, timeout)
        .unwrap();
    assert_eq!(trace.source, "off");
    assert!(!trace.client_cached);
    drop(direct);
}
