use super::{attachment_messages, media, model_media};
use serde_json::json;
use std::fs;

#[test]
fn gpt_video_paths_preserve_images_and_ordinary_video_delivery() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(uuid::Uuid::new_v4().to_string());
    let workspace = root.join("project");
    let data = root.join("data");
    fs::create_dir_all(&workspace).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(workspace.join("clip.mp4"), b"video bytes").unwrap();
    let document = json!({});
    for local in [true, false] {
        let mut writer = media::Writer::new(&data, &workspace, &workspace, &document);
        let user = json!({"role":"user","content":"Inspect","message_id":"msg_a"});
        let item = json!({"images":[{"data_url":"data:image/png;base64,iVBORw0KGgo=","path":"sample.png"}],"videos":["clip.mp4"],"files":["notes.txt"]});
        let input = super::MediaInput { images: true, videos: !local };
        let saved = attachment_messages(&mut writer, user, &item, false, input).unwrap();
        writer.publish_index("conv_a", &saved).unwrap();
        let projected = model_media(&saved, &data, &workspace, &workspace, &document);
        let text = serde_json::to_string(&projected).unwrap();
        assert!(text.contains("clip.mp4") && text.contains("notes.txt"));
        assert!(text.contains("data:image/png"));
        assert!(!text.contains("data:video/mp4"));
        assert!(text.contains("尚未进入你的上下文，需要调用工具阅读"));
    }
    fs::remove_dir_all(root).unwrap();
}
