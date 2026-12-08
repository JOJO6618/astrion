use crate::runtime::{Runtime, Task, TaskStart, thinking::ThinkingStream};
use serde_json::{Value, json};
use tokio::sync::oneshot;

#[test]
fn ordered_stream_keeps_late_summaries_projection_and_partial_response() {
    let root = std::env::temp_dir().join(format!("astrion-blocks-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("project")).unwrap();
    let runtime = Runtime::open(root.join("data")).unwrap();
    runtime
        .bind_workspace("default", &root.join("project"))
        .unwrap();
    let session = runtime.create_session("default", &json!({})).unwrap();
    let conversation = session["conversation_id"].as_str().unwrap();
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
            conversation.into(),
            cancel,
        ),
    );
    let mut stream = ThinkingStream::new(&runtime, "task", "response", None);
    for (order, kind, text) in [
        (0, "thinking", "R1"),
        (1, "text", "T1"),
        (2, "thinking", "R2"),
        (3, "text", "T2"),
    ] {
        stream.select(&json!({"item_id":format!("item{order}"),"output_index":order}));
        if kind == "thinking" {
            stream.push(text).unwrap();
            stream.native_summary(text);
        } else {
            stream.push_text(text).unwrap();
        }
    }
    stream.select(&json!({"item_id":"item0","output_index":0}));
    stream.native_summary("late R1 summary");
    // A late summary must not close T2 or create another block.
    let activity = runtime.store().unwrap().tasks["task"].activity(0);
    let actions = crate::runtime::thinking::display_actions(&activity);
    assert_eq!(actions.len(), 4);
    assert_eq!(actions[0]["thinkingSummary"], "late R1 summary");
    assert_eq!(actions[2]["thinkingSummary"], "R2");
    assert_eq!(actions[3]["streaming"], true);
    let partial = runtime.store().unwrap().tasks["task"]
        .interrupted_chat_response("stopped")
        .unwrap();
    assert_eq!(partial["content"], "T1T2");
    assert_eq!(partial["reasoning_content"], "R1R2");
    assert_eq!(partial["display_blocks"].as_array().unwrap().len(), 4);
    stream.end().unwrap();
    stream.keep();
    let mut document =
        json!({"messages":[{"message_id":"response","display_blocks":stream.display_blocks()}]});
    crate::runtime::thinking::decorate(
        &root.join("data/conversations/default"),
        conversation,
        &mut document,
    );
    assert_eq!(
        document["messages"][0]["display_blocks"][0]["thinking_summary"]["text"],
        "late R1 summary"
    );
    assert_eq!(
        document["messages"][0]["display_blocks"][2]["thinking_summary"]["text"],
        "R2"
    );
    // Projection does not depend on any retained events.
    for _ in 0..20_100 {
        runtime.emit("task", "fixture-noop", json!({})).unwrap();
    }
    assert!(
        runtime.store().unwrap().tasks["task"].activity(0)["window_start"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        crate::runtime::thinking::display_actions(
            &runtime.store().unwrap().tasks["task"].activity(0)
        )
        .len(),
        4
    );
    drop(stream);
    drop(runtime);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn text_first_and_provider_order_are_supported_and_reset_clears_attempt() {
    use super::apply;
    let mut blocks: Vec<Value> = Vec::new();
    for (index, (id, kind, order)) in [("t1", "text", 1), ("r1", "thinking", 0), ("t2", "text", 2)]
        .into_iter()
        .enumerate()
    {
        apply(
            &mut blocks,
            &format!("{kind}_start"),
            &json!({"block_id":id,"block_order":order,"response_message_id":"response"}),
            index as u64,
            0.0,
        );
        apply(
            &mut blocks,
            &format!("{kind}_chunk"),
            &json!({"block_id":id,"content":id}),
            index as u64,
            0.0,
        );
    }
    assert_eq!(
        blocks
            .iter()
            .map(|block| block["block_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["r1", "t1", "t2"]
    );
    apply(
        &mut blocks,
        "text_end",
        &json!({"block_id":"t2","full_content":"T2"}),
        10,
        0.0,
    );
    assert_eq!(blocks[1]["content"], "t1");
    assert_eq!(blocks[2]["content"], "T2");
    apply(&mut blocks, "stream_reset", &json!({}), 11, 0.0);
    assert!(blocks.is_empty());
}

#[test]
fn tool_preparation_merges_with_provider_content_order() {
    let actions = vec![
        json!({"id":"r1","blockOrder":0,"start_idx":1}),
        json!({"id":"t1","blockOrder":2,"start_idx":4}),
        json!({"id":"r2","blockOrder":4,"start_idx":8}),
    ];
    let merged = crate::runtime::thinking::with_tools(
        actions,
        vec![
            json!({"id":"tool1","blockOrder":1,"start_idx":2}),
            json!({"id":"tool2","blockOrder":3,"start_idx":5}),
        ]
        .into_iter(),
    );
    assert_eq!(
        merged
            .iter()
            .map(|action| action["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["r1", "tool1", "t1", "tool2", "r2"]
    );
}

#[test]
fn citation_cleanup_keeps_display_protocol_and_aggregate_text_equal() {
    let mut message = json!({"message_id":"response","role":"assistant","content":"first【cite:unknown】last【cite:invalid】",
        "display_blocks":[{"id":"t1","type":"text","content":"first【cite:unknown】"}, {"id":"r1","type":"thinking","content":"reason"}, {"id":"t2","type":"text","content":"last【cite:invalid】"}],
        "responses_output_items":[{"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"first【cite:unknown】"}]}, {"type":"reasoning"}, {"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"last【cite:invalid】"}]}]});
    crate::tools::web::annotate(&mut message, &[]);
    assert_eq!(message["content"], "firstlast");
    assert_eq!(message["display_blocks"][0]["content"], "first");
    assert_eq!(message["display_blocks"][2]["content"], "last");
    assert_eq!(
        message["responses_output_items"][2]["content"][0]["text"],
        "last"
    );
    assert_eq!(
        crate::runtime::thinking::text_corrections(&message)[1]["block_id"],
        "t2"
    );
}
