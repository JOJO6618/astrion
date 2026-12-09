use super::*;
use axum::{Router, routing::post};

async fn run_batch(introduction: Value, expect_card: bool) {
    let fixture = Fixture::new();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let calls = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route("/chat/completions", post({
        let requests = requests.clone();
        let calls = calls.clone();
        move |axum::Json(body): axum::Json<Value>| {
            requests.lock().unwrap().push(body);
            let index = calls.fetch_add(1, Ordering::SeqCst);
            let introduction = introduction.clone();
            async move {
                let delta = if index == 0 {
                    json!({"tool_calls":[
                        {"index":0,"id":"intro","type":"function","function":{"name":"send_message_to_user","arguments":introduction.to_string()}},
                        {"index":1,"id":"card","type":"function","function":{"name":"send_message_to_user","arguments":json!({"intent":"提供形象编辑","type":"card","card":{"type":"avatar"}}).to_string()}}
                    ]})
                } else { json!({"content":"internal"}) };
                let part = json!({"choices":[{"index":0,"delta":delta,"finish_reason":null}]});
                let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":if index==0{"tool_calls"}else{"stop"}}]});
                ([("content-type","text/event-stream")], format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"))
            }
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    state::save(&fixture.root.join("config/custom_models.json"), &json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"}]})).unwrap();
    let service = fixture.service(Runtime::open(&fixture.data).unwrap());
    service
        .configure(&json!({"enabled":true,"model":"fixture"}))
        .unwrap();
    {
        let mut saved = service.state().unwrap();
        saved.welcomed = true;
        service.persist(&saved).unwrap();
    }
    service
        .accept_user(&json!({"message_id":"human","message":"Show avatar settings"}))
        .unwrap();
    service.flush().unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while service.snapshot().unwrap()["running"] == true {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let history = service.history(None, 20).unwrap();
    let rows = history["messages"].as_array().unwrap();
    assert_eq!(rows.iter().any(|row| row["type"] == "card"), expect_card);
    if expect_card {
        assert_eq!(rows[1]["type"], "text");
        assert_eq!(rows[1]["status"], "sent");
        assert_eq!(rows[2]["type"], "card");
    } else {
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(service.snapshot().unwrap()["error"].is_null());
        let requests = requests.lock().unwrap();
        let results = requests[1]["messages"].as_array().unwrap();
        assert!(results.iter().any(|row| {
            row["role"] == "tool"
                && row["content"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("asta_introduction_not_delivered")
        }));
    }
    server.abort();
}

#[tokio::test]
async fn asta_real_batch_delivers_introduction_before_card() {
    run_batch(
        json!({"intent":"介绍设置","type":"text","text":"You can edit my appearance here"}),
        true,
    )
    .await;
}

#[tokio::test]
async fn asta_real_batch_blocks_card_after_send_error() {
    run_batch(
        json!({"intent":"介绍设置","type":"text","text":"partial intro","card":{"type":"avatar"}}),
        false,
    )
    .await;
}

#[tokio::test]
async fn asta_real_batch_schema_failure_sends_no_card() {
    // A failed introduction blocks the card and returns both errors to the model.
    run_batch(
        json!({"type":"text","text":"missing required intent"}),
        false,
    )
    .await;
}
