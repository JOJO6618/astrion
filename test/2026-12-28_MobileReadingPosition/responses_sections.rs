use super::{StreamDelta, collect_responses};
use serde_json::json;

#[tokio::test]
async fn sse_separates_display_sections_without_changing_aggregate_reasoning() {
    let mut body = String::new();
    for (item, index, text) in [(0, 0, "**first**"), (0, 1, "second"), (1, 0, "third")] {
        let section = json!({
            "type": "response.reasoning_summary_text.done",
            "item_id": format!("item{item}"), "output_index": item,
            "summary_index": index, "text": text,
        });
        body.push_str(&format!("data: {section}\n\n"));
    }
    for event in [
        json!({"type":"response.output_text.delta","delta":"answer"}),
        json!({"type":"response.completed","response":{"output":[]}}),
    ] {
        body.push_str(&format!("data: {event}\n\n"));
    }
    let response = axum::http::Response::new(body);
    let mut id = String::new();
    let mut sections = Vec::new();
    let completion = collect_responses(response.into(), &[], "test".into(), |delta| match delta {
        StreamDelta::ContentBlock(block) => {
            id = block["item_id"].as_str().unwrap_or_default().into()
        }
        StreamDelta::NativeSummaryThinking(text) => sections.push((id.clone(), text.to_owned())),
        _ => (),
    })
    .await
    .unwrap();
    assert_eq!(
        sections,
        [
            ("item0".into(), "first".into()),
            ("item0".into(), "second".into()),
            ("item1".into(), "third".into())
        ]
    );
    assert_eq!(
        completion.message["reasoning_content"],
        "first\n\nsecond\n\nthird"
    );
    assert_eq!(completion.message["content"], "answer");
}
