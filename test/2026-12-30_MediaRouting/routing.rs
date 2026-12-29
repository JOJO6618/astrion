use super::{MediaInput, attachment_messages, guidance_item, media, model_media};
use serde_json::json;
use std::fs;

#[test]
fn attachment_delivery_survives_replay_with_and_without_blobs() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(uuid::Uuid::new_v4().to_string());
    let data = root.join("data");
    let uploads = root.join(".astrion/user_upload");
    let tree = root.join("tree");
    for dir in [&data, &uploads, &tree] {
        fs::create_dir_all(dir).unwrap();
    }
    let paths = |ext: &str, count| {
        (1..=count)
            .map(|n| {
                let name = format!("{n}.{ext}");
                fs::write(uploads.join(&name), name.as_bytes()).unwrap();
                format!(".astrion/user_upload/{name}")
            })
            .collect::<Vec<_>>()
    };
    let pictures = paths("png", 10);
    let clips = paths("mp4", 12);
    let document = json!({});
    for (n, m, images, videos, guide, expected) in [
        (10, 2, true, true, false, (9, 0)),
        (1, 2, true, true, false, (1, 0)),
        (0, 12, true, true, false, (0, 1)),
        (0, 2, true, false, false, (0, 0)),
        (10, 2, false, false, false, (0, 0)),
        (10, 2, true, true, true, (0, 0)),
    ] {
        let item = guidance_item(
            &json!({"images":&pictures[..n],"videos":&clips[..m],"media_paths_only":guide}),
        )
        .unwrap();
        let user = json!({"role":"user","content":"read","message_id":"msg_test"});
        let mut writer = media::Writer::new(&data, &root, &tree, &document);
        let mut rows = attachment_messages(
            &mut writer,
            user,
            &item,
            false,
            MediaInput { images, videos },
        )
        .unwrap();
        writer.publish_index("conv_test", &rows).unwrap();
        assert_eq!(rows[0]["media_refs"].as_array().unwrap().len(), n + m);
        let notices = serde_json::to_string(&rows[1..]).unwrap();
        assert!(notices.contains("尚未进入你的上下文，需要调用工具阅读"));
        for path in pictures[..n].iter().chain(&clips[..m]) {
            assert!(notices.contains(path));
        }
        for fallback in [false, true] {
            if fallback {
                rows[0]["media_refs"] = json!([]);
                rows[0]["metadata"]["media_refs"] = json!([]);
            }
            let projected = model_media(&rows, &data, &root, &tree, &document);
            let count = |kind: &str| {
                projected[0]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|part| part["type"] == kind)
                    .count()
            };
            assert_eq!((count("image_url"), count("video_url")), expected);
            let text = serde_json::to_string(&projected).unwrap();
            assert!(!text.contains("MTAucG5n")); // 10.png
            assert!(!text.contains("Mi5tcDQ=")); // 2.mp4
        }
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn agent_http_routing_and_next_turn_keep_only_the_selected_content() {
    use crate::{
        runtime::{ModelConfig, Runtime},
        tools::ToolSet,
    };
    use axum::{Json, Router, routing::post};
    use serde_json::Value;
    use std::time::Duration;
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(uuid::Uuid::new_v4().to_string());
    let workspace = root.join("workspace");
    let data = root.join("data");
    fs::create_dir_all(workspace.join(".astrion/user_upload")).unwrap();
    fs::create_dir_all(&data).unwrap();
    let files = |count, ext: &str| {
        (1..=count)
            .map(|i| {
                let path = format!(".astrion/user_upload/{i}.{ext}");
                fs::write(workspace.join(&path), path.as_bytes()).unwrap();
                path
            })
            .collect::<Vec<_>>()
    };
    let pictures = files(10, "png");
    let clips = files(2, "mp4");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/chat/completions", listener.local_addr().unwrap());
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route("/chat/completions", post(move |Json(body): Json<Value>| {
        tx.send(body).unwrap();
        async move {
            let end = json!({"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}]});
            ([("content-type","text/event-stream")], format!("data: {end}\n\ndata: [DONE]\n\n"))
        }
    }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let rt = Runtime::open(&data).unwrap();
    rt.bind_workspace_with_tools(
        "sample",
        &workspace,
        ToolSet::for_workspace(&workspace, &data).unwrap(),
    )
    .unwrap();
    let mut conversation = Value::Null;
    for (mut payload, mode, images, videos) in [
        (
            json!({"images":pictures,"videos":clips}),
            "image,video",
            9,
            0,
        ),
        (json!({"message":"next"}), "image,video", 9, 0),
        (json!({"videos":clips}), "image,video", 0, 1),
        (json!({"videos":clips}), "image", 0, 0),
        (json!({"images":pictures,"videos":clips}), "text", 0, 0),
    ] {
        let mut model = ModelConfig::fixed(url.clone(), None, "mock".into());
        model.prompt_multimodal = mode;
        if payload["message"] == "next" {
            payload["conversation_id"] = conversation.clone();
        } else {
            payload["message"] = json!("inspect");
        }
        let accepted = rt.create_task("sample", &payload, model).unwrap();
        conversation = accepted["data"]["conversation_id"].clone();
        let id = accepted["data"]["task_id"].as_str().unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let poll = rt.poll_task("sample", id, 0).unwrap();
                if poll["data"]["status"] != "running" {
                    assert_eq!(poll["data"]["status"], "succeeded", "{poll}");
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        let sent = rx.try_recv().unwrap()["messages"].to_string();
        assert_eq!(sent.matches("data:image/png").count(), images);
        assert_eq!(sent.matches("data:video/mp4").count(), videos);
        assert!(sent.contains(&clips[1]) && sent.contains("尚未进入你的上下文，需要调用工具阅读"));
        if images > 0 || mode == "text" {
            assert!(sent.contains(&pictures[9]));
        }
    }
    server.abort();
    drop(rt);
    fs::remove_dir_all(root).unwrap();
}
