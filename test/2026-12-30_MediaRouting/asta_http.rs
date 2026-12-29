use super::{state, tests::Fixture};
use crate::runtime::{Runtime, guidance::media::store_verified_media};
use axum::{Json, Router, routing::post};
use serde_json::{Value, json};
use std::time::Duration;

#[tokio::test]
async fn asta_http_defers_then_reads_only_its_attached_tenth_image() {
    let fixture = Fixture::new();
    let mut refs = Vec::new();
    for n in 1..=11 {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(n, 1)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        refs.push(
            store_verified_media(&fixture.data, bytes.get_ref(), "image/png", "image", None)
                .unwrap(),
        );
    }
    let link = |n: usize| format!("/api/asta/media/{}", refs[n]["media_id"].as_str().unwrap());
    let tenth = link(9);
    let calls = [tenth.clone(), link(10)].iter().enumerate().map(|(i, path)| json!({
        "index":i,"id":format!("read{i}"),"type":"function",
        "function":{"name":"read_mediafile","arguments":json!({"intent":"查看图片","path":path}).to_string()}
    })).collect::<Vec<_>>();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route("/chat/completions", post(move |Json(body): Json<Value>| {
        let done = body["messages"].as_array().unwrap().iter().any(|m| m["role"] == "tool");
        tx.send(body).unwrap();
        let delta = if done { json!({"content":"done"}) } else { json!({"tool_calls":calls}) };
        async move {
            let chunk = json!({"choices":[{"index":0,"delta":delta,"finish_reason":null}]});
            let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":if done {"stop"} else {"tool_calls"}}]});
            ([("content-type","text/event-stream")], format!("data: {chunk}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    state::save(&fixture.root.join("config/custom_models.json"), &json!({"models":[{
        "model_name":"fixture","model_id":"fixture","url":url,"apikey":"synthetic","multimodal":"image"
    }]})).unwrap();
    let service = fixture.service(Runtime::open(&fixture.data).unwrap());
    service
        .configure(&json!({"enabled":true,"model":"fixture"}))
        .unwrap();
    {
        let mut state = service.state().unwrap();
        state.welcomed = true;
        service.persist(&state).unwrap();
    }
    service
        .accept_user(&json!({"message_id":"ten-images","message":"Inspect","images":&refs[..10]}))
        .unwrap();
    service.flush().unwrap();
    let first = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap()
        .unwrap();
    let second = tokio::time::timeout(Duration::from_secs(10), rx.recv())
        .await
        .unwrap()
        .unwrap();
    let initial = first["messages"].to_string();
    assert_eq!(initial.matches("data:image/png").count(), 9);
    assert!(initial.contains(&tenth) && initial.contains("尚未进入你的上下文，需要调用工具阅读"));
    let rows = second["messages"].as_array().unwrap();
    let result =
        |id: &str| rows.iter().find(|m| m["tool_call_id"] == id).unwrap()["content"].to_string();
    assert!(
        result("read0").contains("data:image/png"),
        "{}",
        result("read0")
    );
    assert!(
        result("read1").contains("not attached"),
        "{}",
        result("read1")
    );
    server.abort();
}
