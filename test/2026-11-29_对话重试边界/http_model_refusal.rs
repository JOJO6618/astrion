//! 明确拒答（refusal）必须落成 assistant 正文，不能被当成“空回复”再重试。
//!
//! Responses 的拒答来自 `response.refusal.*` / `completed.output[].content[]` 的
//! refusal part，由 model 层回填到 content；Chat Completions 的拒答来自
//! `choices[].delta.refusal`。两条路都再用 `retry::check_reply` 复核一次：
//! 拒答文本非空，因此不构成 EMPTY_REPLY，不会触发空答重试。

use serde_json::json;

use crate::model::retry::check_reply;

use super::{Server, TEST_TIMEOUT, complete_with_usage, event, sse};

const REFUSAL: &str = "I can't help with that request.";

async fn complete(endpoint: &str) -> (serde_json::Value, String) {
    let mut streamed = String::new();
    let completion = tokio::time::timeout(
        TEST_TIMEOUT,
        complete_with_usage(endpoint, None, "fixture", &[], &[], |delta| {
            streamed.push_str(delta)
        }),
    )
    .await
    .unwrap()
    .unwrap();
    (completion.message, streamed)
}

#[tokio::test]
async fn responses_refusal_fills_assistant_content_and_is_not_an_empty_reply() {
    let stream = [
        event(json!({"type":"response.created"})),
        event(json!({"type":"response.refusal.delta","item_id":"msg_1","content_index":0,"delta":"I can't help"})),
        event(json!({"type":"response.refusal.delta","item_id":"msg_1","content_index":0,"delta":" with that request."})),
        event(json!({"type":"response.refusal.done","item_id":"msg_1","content_index":0,"refusal":REFUSAL})),
        event(json!({"type":"response.completed","response":{
            "output":[{"type":"message","id":"msg_1","content":[{"type":"refusal","refusal":REFUSAL}]}]
        }})),
    ]
    .concat();
    let mut server = Server::start(vec![sse(stream)]).await;
    let (message, streamed) = complete(&server.endpoint("/v1/responses/")).await;

    assert_eq!(crate::model::public_history_message(&message), json!({"role": "assistant", "content": REFUSAL}));
    // 正文同时以文本增量下发过一次，前端能看到拒答原文。
    assert_eq!(streamed, REFUSAL);
    assert_eq!(check_reply(&message, |_| false), Ok(()));
    assert_eq!(server.received().await.body["model"], "fixture");
}

#[tokio::test]
async fn chat_completions_refusal_fills_assistant_content_and_is_not_an_empty_reply() {
    let stream = format!(
        "{}{}data: [DONE]\n\n",
        event(json!({"choices":[{"index":0,
            "delta":{"role":"assistant","tool_calls":[],"refusal":"I can't help"},"finish_reason":null}]})),
        event(json!({"choices":[{"index":0,
            "delta":{"refusal":" with that request."},"finish_reason":"stop"}]})),
    );
    let mut server = Server::start(vec![sse(stream)]).await;
    let (message, streamed) = complete(&server.endpoint("/v1/chat/completions")).await;

    assert_eq!(message, json!({"role": "assistant", "content": REFUSAL}));
    assert_eq!(streamed, REFUSAL);
    assert_eq!(check_reply(&message, |_| false), Ok(()));
    assert_eq!(server.received().await.body["model"], "fixture");
}
