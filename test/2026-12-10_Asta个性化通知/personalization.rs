use super::*;
use axum::{Json, Router, routing::post};
use std::time::Duration;
use tokio::sync::Notify;

use crate::runtime::asta::personalization::{BASELINE, FROZEN, is_notice};

const NOTICE: &str = "<astrion_event source=\"personalization_change\">";

fn notices(rows: &[Value]) -> impl Iterator<Item = &str> {
    rows.iter().filter_map(|row| {
        row["content"]
            .as_str()
            .filter(|text| text.starts_with(NOTICE))
    })
}

fn notice_before<'a>(rows: &'a [Value], human: &str) -> &'a str {
    let index = rows.iter().position(|row| row["content"] == human).unwrap();
    assert_eq!(rows[index - 1]["role"], "user");
    let text = rows[index - 1]["content"].as_str().unwrap();
    assert!(
        text.starts_with(NOTICE),
        "Expected a notice before {human}, got {text}"
    );
    text
}

async fn wait_idle(service: &Asta) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while service.snapshot().unwrap()["running"] == true {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(service.snapshot().unwrap()["error"], Value::Null);
}

#[tokio::test]
async fn asta_personalization_notices_follow_human_inputs_and_keep_frozen_system() {
    let fixture = Fixture::new();
    let requests = Arc::new(Mutex::new(Vec::<Value>::new()));
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let handler = {
        let (requests, started, release) = (requests.clone(), started.clone(), release.clone());
        move |Json(body): Json<Value>| {
            let rows = body["messages"].as_array().unwrap();
            let hold = matches!(
                rows.last().unwrap()["content"].as_str(),
                Some("hold for finish" | "hold for guidance")
            );
            let index = {
                let mut requests = requests.lock().unwrap();
                requests.push(body);
                requests.len() - 1
            };
            let (started, release) = (started.clone(), release.clone());
            async move {
                if hold {
                    started.notify_one();
                    release.notified().await;
                }
                let args = json!({"intent":"Reply","type":"text","text":"Reply","end_turn":true});
                let call = json!({"index":0,"type":"function","id":format!("prefs-{index}"),
                    "function":{"name":"send_message_to_user","arguments":args.to_string()}});
                let part = json!({"choices":[{"index":0,"delta":{"tool_calls":[call]},"finish_reason":null}]});
                let end = json!({"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]});
                (
                    [("content-type", "text/event-stream")],
                    format!("data: {part}\n\ndata: {end}\n\ndata: [DONE]\n\n"),
                )
            }
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().route("/chat/completions", post(handler));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    state::save(&fixture.root.join("config/custom_models.json"),
        &json!({"models":[{"model_name":"fixture","model_id":"fixture","url":url,"apikey":"synthetic"}]})).unwrap();
    let prefs_path = fixture.data.join("personalization.json");
    let mut prefs = json!({"enabled":true,"self_identify":"Regular agent","user_name":"Kai","tone":"简洁",
        "reply_language":"en-US","morality_level":"medium","adult_content_restriction":"medium"});
    state::save(&prefs_path, &prefs).unwrap();
    let runtime = Runtime::open(&fixture.data).unwrap();
    let service = fixture.service(runtime.clone());
    service
        .configure(&json!({"enabled":true,"model":"fixture","name":"Lumen"}))
        .unwrap();
    service.state().unwrap().welcomed = true;
    let id = service.state().unwrap().conversation_id.clone();
    let submit = |id, text| {
        service
            .accept_user(&json!({"message_id":id,"message":text}))
            .unwrap()
    };
    let latest = || {
        requests.lock().unwrap().last().unwrap()["messages"]
            .as_array()
            .unwrap()
            .clone()
    };

    submit("first", "first human input");
    service.flush().unwrap();
    wait_idle(&service).await;
    let initial = latest();
    let system = initial[0].clone();
    assert!(system["content"].as_str().unwrap().contains("Lumen"));
    assert_eq!(notices(&initial).count(), 0);

    submit("finish", "hold for finish");
    service.flush().unwrap();
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    prefs["tone"] = json!("轻松");
    prefs["morality_level"] = json!("low");
    prefs["adult_content_restriction"] = json!("high");
    prefs["reply_language"] = json!("zh-CN");
    state::save(&prefs_path, &prefs).unwrap();
    let expected = AstaPersonalization::resolve(&prefs, "Lumen").active.unwrap();
    release.notify_one();
    wait_idle(&service).await;

    service.queue(&json!({"id":"internal-event","source":"fixture","created_at":super::super::super::now(),
        "content":"<astrion_event source=\"fixture\">Background event</astrion_event>"})).unwrap();
    service.flush().unwrap();
    wait_idle(&service).await;
    assert_eq!(notices(&latest()).count(), 0);

    submit("idle-change", "  keep my exact words  ");
    assert_eq!(
        submit("idle-change", "  keep my exact words  ")["duplicate"],
        true
    );
    let mut later = prefs.clone();
    later["user_name"] = json!("Lin");
    state::save(&prefs_path, &later).unwrap();
    service.flush().unwrap();
    wait_idle(&service).await;
    let wire = latest();
    assert_eq!(wire[0], system);
    let text = notice_before(&wire, "  keep my exact words  ");
    assert!(text.contains("语气从「简洁」改为「轻松」。"));
    assert!(text.contains(&expected.morality));
    assert!(text.contains(&expected.adult_content));
    assert!(text.contains("回复语言为 zh-CN"));
    assert!(!text.contains("用户称呼"));
    assert_eq!(notices(&wire).count(), 1);

    state::save(&prefs_path, &prefs).unwrap();
    submit("busy", "hold for guidance");
    service.flush().unwrap();
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    service.configure(&json!({"name":""})).unwrap();
    prefs["self_identify"] = json!("New regular name");
    prefs["considerations"] = json!("Not used by Asta's system prompt");
    state::save(&prefs_path, &prefs).unwrap();
    submit("guidance-one", "first guidance");
    submit("guidance-two", "second guidance");
    service.flush().unwrap();
    release.notify_one();
    wait_idle(&service).await;
    let wire = latest();
    assert_eq!(wire[0], system);
    let text = notice_before(&wire, "first guidance");
    assert!(text.contains("助手自称从「Lumen」改为「Asta」。"));
    assert!(!text.contains("New regular name"));
    assert!(!text.contains("偏好】"));
    assert!(!text.contains("Not used by Asta"));
    assert_eq!(notices(&wire).count(), 2);
    let index = wire
        .iter()
        .position(|row| row["content"] == "first guidance")
        .unwrap();
    assert_eq!(wire[index + 1]["content"], "second guidance");
    assert!(
        !service
            .history(None, 50)
            .unwrap()
            .to_string()
            .contains("personalization_change")
    );
    {
        let store = runtime.store().unwrap();
        let history = store.read("asta", &id).unwrap();
        assert_eq!(
            history.raw()["messages"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| is_notice(row))
                .count(),
            2
        );
        store
            .update_agent_metadata("asta", &id, |metadata| {
                let metadata = metadata.as_object_mut().unwrap();
                metadata.remove(BASELINE);
                metadata.remove(FROZEN);
            })
            .unwrap();
    }

    submit("legacy", "first message after upgrade");
    service.flush().unwrap();
    wait_idle(&service).await;
    let wire = latest();
    let text = notice_before(&wire, "first message after upgrade");
    assert!(text.contains(&crate::runtime::asta_personalization_prompt(&prefs)));
    assert_eq!(notices(&wire).count(), 3);

    submit("unchanged", "next unchanged message");
    service.flush().unwrap();
    wait_idle(&service).await;
    assert_eq!(notices(&latest()).count(), 3);

    prefs["enabled"] = json!(false);
    state::save(&prefs_path, &prefs).unwrap();
    submit("disabled", "first after disabling personalization");
    service.flush().unwrap();
    wait_idle(&service).await;
    let wire = latest();
    let text = notice_before(&wire, "first after disabling personalization");
    assert!(text.contains("个性化已关闭"));
    assert!(text.contains("回复语言为自动检测"));
    assert!(!text.contains("恢复默认自称"));
    assert!(!text.contains(&expected.morality));
    assert_eq!(wire[0], system);
    server.abort();
}
