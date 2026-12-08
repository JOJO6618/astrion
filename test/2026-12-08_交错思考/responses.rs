use astrion_headless::responses::{ResponsesRequest, ResponsesSseParser, build_responses_body};
use serde_json::json;

#[test]
fn provider_identity_and_done_order_survive_without_completed_output() {
    let mut parser = ResponsesSseParser::default();
    for (index, kind) in [
        (2, "reasoning"),
        (0, "reasoning"),
        (1, "message"),
        (3, "message"),
    ] {
        let item = if kind == "reasoning" {
            json!({"type":kind,"id":format!("item{index}"),"encrypted_content":format!("opaque{index}")})
        } else {
            json!({"type":kind,"id":format!("item{index}"),"role":"assistant","phase":if index == 1 {"commentary"} else {"final_answer"},"content":[{"type":"output_text","text":format!("T{index}")}]})
        };
        parser
            .push_data(
                &json!({"type":"response.output_item.done","output_index":index,"item":item})
                    .to_string(),
            )
            .unwrap();
    }
    let chunks = parser
        .push_data(
            &json!({"type":"response.output_text.delta","item_id":"item3","delta":"T3"})
                .to_string(),
        )
        .unwrap();
    assert_eq!(
        chunks[0]["_content_block"],
        json!({"item_id":"item3","output_index":3})
    );
    let chunks = parser.push_data(&json!({"type":"response.reasoning_summary_text.done","item_id":"item0","summary_index":1,"text":"old summary"}).to_string()).unwrap();
    assert_eq!(
        chunks[0]["_content_block"],
        json!({"item_id":"item0","output_index":0})
    );
    parser
        .push_data(r#"{"type":"response.completed"}"#)
        .unwrap();
    let output = parser.output_items();
    assert_eq!(
        output
            .iter()
            .map(|item| item["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["reasoning", "message", "reasoning", "message"]
    );
    assert_eq!(output[1]["phase"], "commentary");
    assert_eq!(output[3]["phase"], "final_answer");
    assert!(output.iter().all(|item| item.get("id").is_none()));
}

#[test]
fn replay_preserves_item_order_and_phase_but_uses_validated_tool_arguments() {
    let messages = vec![
        json!({"role":"assistant","content":"firstlast","display_blocks":[{"type":"text","content":"must not duplicate"}],
        "responses_output_items":[{"type":"reasoning","encrypted_content":"opaque1"},
            {"type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"first"}]},
            {"type":"function_call","call_id":"call1","name":"stale","arguments":"stale"},
            {"type":"reasoning","encrypted_content":"opaque2"},
            {"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"last"}]}],
        "tool_calls":[{"id":"call1","function":{"name":"read_file","arguments":"{\"path\":\"new.txt\"}"}}]}),
        json!({"role":"tool","tool_call_id":"call1","content":"result"}),
    ];
    let body = build_responses_body(ResponsesRequest::new("fixture", &messages));
    let input = body["input"].as_array().unwrap();
    assert_eq!(
        input
            .iter()
            .map(|item| item["type"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "reasoning",
            "message",
            "function_call",
            "reasoning",
            "message",
            "function_call_output"
        ]
    );
    assert_eq!(input[1]["phase"], "commentary");
    assert_eq!(input[4]["phase"], "final_answer");
    assert_eq!(input[2]["name"], "read_file");
    assert_eq!(input[2]["arguments"], "{\"path\":\"new.txt\"}");
    assert!(!body.to_string().contains("must not duplicate"));
}

#[test]
fn completed_output_replaces_done_items_without_duplicates() {
    let mut parser = ResponsesSseParser::default();
    let item = json!({"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"done"}]});
    parser
        .push_data(
            &json!({"type":"response.output_item.done","output_index":0,"item":item}).to_string(),
        )
        .unwrap();
    parser
        .push_data(&json!({"type":"response.completed","response":{"output":[item]}}).to_string())
        .unwrap();
    assert_eq!(parser.output_items().len(), 1);
}
