use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use axum::{
    Router, body::Body, extract::State, http::HeaderMap, response::Response, routing::post,
};
use serde_json::{Value, json};
use tokio::sync::{Mutex, oneshot};
use uuid::Uuid;

use super::{ModelConfig, Runtime, ThinkingWork, normalize_summary};
use crate::{
    catalog::CatalogSource,
    runtime::{Task, TaskStart, automatic_title::external_session_id},
};

const WORKSPACE: &str = "default";
const AUXILIARY: &str = "summary-fixture/fixture";

struct Fixture {
    root: PathBuf,
    runtime: Runtime,
}

impl Fixture {
    fn new() -> Self {
        let root =
            std::env::temp_dir().join(format!("astrion-thinking-summary-{}", Uuid::new_v4()));
        let project = root.join("project");
        let data = root.join("data");
        let config = root.join("config");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&config).unwrap();
        let runtime = Runtime::open(&data).unwrap();
        runtime.bind_workspace(WORKSPACE, &project).unwrap();
        fs::write(
            data.join("personalization.json"),
            json!({
                "thinking_summary_enabled": true, "thinking_summary_model": AUXILIARY,
            })
            .to_string(),
        )
        .unwrap();
        fs::write(data.join("providers.json"), json!({"version":1,"providers":{
            "summary-fixture": {"base_url":"https://opencode.ai/zen/go/v1","api_key":"local-fixture-only",
                "headers":{"x-opencode-session":"stale-session","user-agent":"stale-client"},
                "models":[{"id":"fixture"}]}
        }}).to_string()).unwrap();
        runtime
            .configure_automatic_titles(CatalogSource::with_paths(&root, &config, &data))
            .unwrap();
        Self { root, runtime }
    }

    fn work(&self) -> (String, String, ThinkingWork) {
        let session = self.runtime.create_session(WORKSPACE, &json!({})).unwrap();
        let conversation = session["conversation_id"].as_str().unwrap().to_owned();
        let task = Uuid::new_v4().to_string();
        let (cancel, _) = oneshot::channel();
        self.runtime.store().unwrap().tasks.insert(
            task.clone(),
            Task::new(
                TaskStart {
                    id: task.clone(),
                    created_at: crate::runtime::now(),
                    message: "请分析骑行动画".into(),
                    model_key: None,
                    message_source: None,
                },
                WORKSPACE,
                conversation.clone(),
                cancel,
            ),
        );
        let main = ModelConfig::fixed(
            "http://127.0.0.1:1/chat/completions".into(),
            None,
            "main-fixture".into(),
        );
        let work = ThinkingWork::for_task(&self.runtime, &task, &main)
            .expect("configured auxiliary summary");
        (task, conversation, work)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn auxiliary_opencode_headers_use_the_original_conversation_session() {
    let fixture = Fixture::new();
    let (_, first_id, first) = fixture.work();
    let (_, second_id, second) = fixture.work();
    let session = external_session_id(&fixture.root.join("data"), WORKSPACE, &first_id).unwrap();
    assert_eq!(
        first.job.model.options.headers["x-opencode-session"],
        session
    );
    assert_eq!(
        first.job.model.options.headers["user-agent"],
        "Astrion/1.0.0"
    );
    assert_ne!(
        first.job.model.options.headers["x-opencode-session"],
        second.job.model.options.headers["x-opencode-session"]
    );
    assert_ne!(first_id, second_id);
}

#[test]
fn summary_output_has_no_language_length_word_count_or_punctuation_filter() {
    for text in [
        "设计动态鹈鹕骑车的单文件 SVG 动画",
        "Review",
        "Review the animation structure and pedal movement",
        "核对 SVG：轮轴、踏板与脚部运动。",
    ] {
        assert_eq!(normalize_summary(text).as_deref(), Some(text));
    }
    assert_eq!(
        normalize_summary(" \n 核对\t输入 \r\n").as_deref(),
        Some("核对 输入")
    );
    assert_eq!(normalize_summary(" \n\t"), None);
}

#[derive(Clone)]
struct Upstream {
    text: &'static str,
    responses: bool,
    requests: Arc<Mutex<Vec<HeaderMap>>>,
}

async fn complete(State(mock): State<Upstream>, headers: HeaderMap) -> Response {
    mock.requests.lock().await.push(headers);
    let body = if mock.responses {
        [
            json!({"type":"response.output_text.delta","delta":mock.text}),
            json!({"type":"response.completed","response":{"output":[]}}),
        ]
        .into_iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect::<String>()
    } else {
        format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices":[{"index":0,"delta":{"role":"assistant","content":mock.text}}]}),
            json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]})
        )
    };
    Response::builder()
        .header("content-type", "text/event-stream")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn long_chat_and_responses_auxiliary_summaries_are_published_and_saved() {
    let fixture = Fixture::new();
    for (responses, text) in [
        (false, "设计动态鹈鹕骑车的单文件 SVG 动画"),
        (true, "Review the animation structure and pedal movement"),
    ] {
        let (task, conversation, mut work) = fixture.work();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let path = if responses {
            "/responses"
        } else {
            "/chat/completions"
        };
        let app = Router::new()
            .route(path, post(complete))
            .with_state(Upstream {
                text,
                responses,
                requests: requests.clone(),
            });
        let (stop, stopped) = oneshot::channel::<()>();
        let server = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = stopped.await;
                })
                .await
                .unwrap();
        });
        // Keep the selected OpenCode headers while directing the transport to a local mock.
        work.job.model.endpoint = format!("http://{address}{path}");
        let response = format!("msg_{}", Uuid::new_v4().simple());
        let stream = work.start(&response);
        stream.push(&"分析动画结构与运动关系。".repeat(25));
        work.keep(stream);
        tokio::time::timeout(Duration::from_secs(8), work.finish())
            .await
            .unwrap();
        let poll = fixture.runtime.poll_task(WORKSPACE, &task, 0).unwrap();
        let summary = poll["data"]["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["type"] == "thinking_summary")
            .expect("long summary event");
        assert_eq!(summary["data"]["summary"], text);
        assert_eq!(summary["data"]["response_message_id"], response);
        let saved: Value = serde_json::from_slice(
            &fs::read(
                fixture
                    .root
                    .join("data/conversations/default/thinking_summaries")
                    .join(format!("{conversation}.json")),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(saved["responses"][&response]["text"], text);
        let received = requests.lock().await;
        assert_eq!(
            received.len(),
            1,
            "long output must not cause another request"
        );
        assert_eq!(received[0]["user-agent"], "Astrion/1.0.0");
        assert_eq!(
            received[0]["x-opencode-session"].to_str().unwrap(),
            work.job.model.options.headers["x-opencode-session"]
                .as_str()
                .unwrap()
        );
        drop(received);
        let _ = stop.send(());
        server.await.unwrap();
    }
}
