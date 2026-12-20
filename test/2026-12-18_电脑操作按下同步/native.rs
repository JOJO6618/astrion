// Compiled only in the temporary copy of platform-macos::input::mouse.
use super::{click_at_xy_chromium, click_at_xy_native_mouse, post_sink::Capture};
use cua_driver_core::astrion_click::{down, forward, request_id, spawn_blocking};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};

async fn captured(chromium: bool, count: usize) {
    let (mut writer, reader) = tokio::io::duplex(4096);
    let (finish, wait_for_reader) = tokio::sync::oneshot::channel();
    let call = async move {
        let posted = spawn_blocking(move || {
            // Capture is thread-local. Install it inside the same blocking closure
            // that constructs the events, before any call to a mouse primitive.
            let capture = Capture::start(true);
            let click = if chromium {
                click_at_xy_chromium
            } else {
                click_at_xy_native_mouse
            };
            click(12345, 100.0, 100.0, 10.0, 10.0, 7, count, &[]).unwrap();
            capture.posted()
        })
        .await
        .unwrap();
        // The tool result cannot be returned until all press messages arrive.
        wait_for_reader.await.unwrap();
        posted
    };
    let observe = async move {
        let mut lines = BufReader::new(reader).lines();
        for tap in 1..=count {
            let line = lines.next_line().await.unwrap().unwrap();
            let msg: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(msg["method"], "notifications/astrion/click");
            assert_eq!(msg["params"]["requestId"], 23);
            assert_eq!(msg["params"]["tap"], tap);
            assert!(msg["params"]["startedAt"].as_u64().unwrap() > 0);
        }
        finish.send(()).unwrap();
        lines
    };
    tokio::time::timeout(Duration::from_secs(5), async {
        let (result, mut lines) = tokio::join!(forward(Some(23), call, &mut writer), observe);
        drop(writer);
        assert!(lines.next_line().await.unwrap().is_none());
        let events = result.unwrap();
        assert_eq!(
            events.iter().filter(|e| e.event == "LeftMouseDown").count(),
            count + usize::from(chromium)
        );
    })
    .await
    .expect("press notifications must arrive before the result");
}

#[tokio::test]
async fn three_native_down_edges_before_reply() {
    captured(false, 3).await;
}

#[tokio::test]
async fn chromium_primer_is_not_a_target_press() {
    captured(true, 2).await;
}

#[tokio::test]
async fn opt_in_is_per_call_and_fast_return_drains_exactly_once() {
    let mut request: cua_driver_core::protocol::Request = serde_json::from_value(json!({
        "jsonrpc":"2.0", "method":"tools/call", "id":9,
        "params":{"name":"click", "_meta":{"astrion/click-v1":9}}
    }))
    .unwrap();
    assert_eq!(request_id(&request), Some(9));
    request.id = Some(json!(10));
    assert!(request_id(&request).is_none());
    request.id = Some(json!(9));
    request.params.as_mut().unwrap()["name"] = json!("scroll");
    assert!(request_id(&request).is_none());
    let mut output = Vec::new();
    forward(None, async { down(1) }, &mut output).await.unwrap();
    assert!(output.is_empty());
    forward(
        Some(10),
        async {
            down(1);
            down(1);
            down(3);
            down(2);
        },
        &mut output,
    )
    .await
    .unwrap();
    let taps: Vec<_> = std::str::from_utf8(&output)
        .unwrap()
        .lines()
        .map(|line| {
            let event: Value = serde_json::from_str(line).unwrap();
            assert_eq!(event["params"]["requestId"], 10);
            event["params"]["tap"].as_u64().unwrap()
        })
        .collect();
    assert_eq!(taps, [1, 2]);
}
