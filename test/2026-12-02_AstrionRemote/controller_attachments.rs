use super::{attachment_messages, media, model_media};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

#[test]
fn remote_submissions_keep_uploaded_images_local_across_history_replay() {
    let root = std::env::temp_dir().canonicalize().unwrap().join(format!("astrion-attachments-{}", Uuid::new_v4()));
    let workspace = root.join("project");
    let data = root.join("data");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&data).unwrap();
    let document = json!({});
    let mut writer = media::Writer::new(&data, &workspace, &workspace, &document);
    let user = json!({"role":"user", "content":"Read my attachment"});
    let mut item = json!({"images":[{"data_url":"data:image/png;base64,iVBORw0KGgo=","path":"upload/image.png"}],"files":["local.txt"]});
    let input = super::MediaInput { images: true, videos: false };
    let mut history = attachment_messages(&mut writer, user.clone(), &item, false, input).unwrap();
    let local_count = history.len();
    for (remote_at_enqueue, remote_at_delivery) in [(true, false), (false, true), (true, true)] {
        item["local_attachments_only"] = json!(remote_at_enqueue);
        let messages = attachment_messages(&mut writer, user.clone(), &item, remote_at_delivery, input).unwrap();
        assert_eq!(messages[0]["metadata"]["media_paths_only"], true);
        assert_eq!(messages[0]["media_refs"].as_array().unwrap().len(), 1);
        assert!(messages[1]["content"].as_str().unwrap().contains("切回本地工作区"));
        assert!(messages[1]["content"].as_str().unwrap().contains("local.txt"));
        history.extend(messages);
    }
    // Release the media index lock and Windows directory handles before teardown.
    drop(writer);
    let replay = model_media(&history, &data, &workspace, &workspace, &document);
    assert!(replay[0]["content"].as_array().unwrap().iter().any(|part| part["type"] == "image_url"));
    assert!(replay[local_count..].iter().all(|message| message["content"].is_string()));
    assert!(!Value::Array(replay[local_count..].to_vec()).to_string().contains("iVBORw0KGgo="));
    fs::remove_dir_all(root).unwrap();
}
