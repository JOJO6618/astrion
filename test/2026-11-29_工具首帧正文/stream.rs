use super::{Assistant, StreamDelta};
use serde_json::json;

#[test]
fn publishes_text_and_thinking_before_the_first_tool_and_filters_later_argument_echoes() {
    let mut assistant = Assistant::default();
    let mut events = Vec::new();
    let deltas = [
        json!({"content":"我来"}),
        json!({"reasoning_content":"需要查时间", "content":"查一下。", "tool_calls":[{
            "index":0, "id":"call_1", "type":"function", "function":{"name":"clock","arguments":"{"}
        }]}),
        json!({"content":"}", "tool_calls":[{"index":0,"function":{"arguments":"}"}}]}),
    ];
    for delta in deltas {
        assistant
            .push_value(
                json!({"choices":[{"index":0,"delta":delta}]}),
                &mut |update| match update {
                    StreamDelta::Text(text) => events.push(format!("text {text}")),
                    StreamDelta::Thinking(text) => events.push(format!("thinking {text}")),
                    StreamDelta::ToolCall(call) => events.push(format!("tool {}", call.arguments)),
                    _ => panic!("unexpected stream event"),
                },
            )
            .unwrap();
    }
    assert_eq!(
        events,
        [
            "text 我来",
            "thinking 需要查时间",
            "text 查一下。",
            "tool {",
            "tool {}"
        ]
    );
    let message = assistant.finish().unwrap().message;
    assert_eq!(message["content"], "我来查一下。");
    assert_eq!(message["reasoning_content"], "需要查时间");
    assert_eq!(message["tool_calls"][0]["function"]["arguments"], "{}");
}
