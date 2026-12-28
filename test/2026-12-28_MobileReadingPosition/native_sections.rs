use crate::runtime::{Runtime, Task, TaskStart, thinking::ThinkingStream};
use serde_json::json;
use tokio::sync::oneshot;

#[test]
fn native_paragraphs_are_local_to_the_selected_item_even_after_interruption() {
    let root = std::env::temp_dir().join(format!("astrion-paragraphs-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("workspace")).unwrap();
    let runtime = Runtime::open(root.join("data")).unwrap();
    runtime
        .bind_workspace("default", &root.join("workspace"))
        .unwrap();
    let session = runtime.create_session("default", &json!({})).unwrap();
    let (cancel, _) = oneshot::channel();
    runtime.store().unwrap().tasks.insert(
        "task".into(),
        Task::new(
            TaskStart {
                id: "task".into(),
                created_at: crate::runtime::now(),
                message: "fixture".into(),
                model_key: None,
                message_source: None,
            },
            "default",
            session["conversation_id"].as_str().unwrap().into(),
            cancel,
        ),
    );
    let mut stream = ThinkingStream::new(&runtime, "task", "response", None);
    for (order, section) in [
        (0, "A"),
        (0, "B"),
        (1, "C"),
        (2, "D"),
        (0, "late"),
        (2, "E"),
    ] {
        stream.select(&json!({"item_id":format!("item{order}"),"output_index":order}));
        stream.push_native(section).unwrap();
        stream.native_summary(section);
    }
    let mut saved = json!({});
    stream.attach(&mut saved);
    let store = runtime.store().unwrap();
    let task = &store.tasks["task"];
    let interrupted = task.interrupted_chat_response("stopped").unwrap();
    let actions = crate::runtime::thinking::display_actions(&task.activity(0));
    for (index, text) in ["A\n\nB\n\nlate", "C", "D\n\nE"].iter().enumerate() {
        assert_eq!(actions[index]["content"], *text);
        assert_eq!(saved["display_blocks"][index]["content"], *text);
        assert_eq!(interrupted["display_blocks"][index]["content"], *text);
    }
    assert_eq!(saved["reasoning_content"], "A\n\nB\n\nlate\n\nC\n\nD\n\nE");
    assert_eq!(saved["reasoning_content"], interrupted["reasoning_content"]);
    drop(store);
    drop(stream);
    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
}
