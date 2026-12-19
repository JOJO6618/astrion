use super::{Value, for_request, json, render};

fn definitions() -> Value {
    json!([
        {"type":"function","function":{
            "name":"inspect","description":"中文  描述\n  第二行","strict":false,
            "parameters":{"type":"object","properties":{"target":{
                "anyOf":[{"type":"string","enum":["a", "a b"]},{"type":"null"}]
            }},"required":["target"],"additionalProperties":false}
        }},
        {"type":"function","extension":{"version":2},"function":{
            "name":"mcp__fixture__read","parameters":{"type":"object","properties":{
                "intent":{"type":"string"},"args":{"type":"array","items":{"type":"integer"}}
            }}
        }}
    ])
}

fn check_definitions(text: &str, expected: &Value) {
    let (header, block) = text.split_once("\n\n```json\n").unwrap();
    let block = block.strip_suffix("\n```").unwrap();
    assert!(header.contains("call_loaded_tool"));
    assert!(block.starts_with("[\n  {\n    \"type\": \"function\",\n    \"function\": {\n"));
    assert_eq!(serde_json::from_str::<Value>(block).unwrap(), *expected);
    assert_eq!(block, serde_json::to_string_pretty(expected).unwrap());
}

#[test]
fn single_definition_retains_array_and_message_even_without_optional_statuses() {
    let one = json!([definitions()[0]]);
    let text = render(
        "load_tools",
        json!({"success":true,"tools":one,"loaded_now":["inspect"],"already_loaded":[],"unavailable":[],"message":"use call_loaded_tool"}),
    );
    check_definitions(&text, &one);
    assert!(text.contains("loaded_now: inspect"));
    assert!(!text.contains("unavailable") && !text.contains("already_loaded"));
    let failed = render(
        "load_tools",
        json!({"success":false,"error":"unavailable","unavailable":["missing"]}),
    );
    assert!(failed.contains("missing") && failed.contains("ERROR") && !failed.contains("```"));
}

#[test]
fn live_and_replayed_definitions_match_both_protocols() {
    let tools = definitions();
    let receipt = json!({"success":true,"tools":tools,"loaded_now":["inspect"],"already_loaded":["mcp__fixture__read"],"unavailable":["missing"],"message":"use call_loaded_tool"});
    let history = vec![
        json!({"role":"assistant","tool_calls":[{"type":"function","id":"load-1","function":{"name":"load_tools","arguments":"{}"}}]}),
        json!({"role":"tool","tool_call_id":"load-1","content":receipt.to_string()}),
    ];
    let mut live = history.clone();
    live[1]["name"] = json!("load_tools");
    let request = for_request(&history);
    let text = request[1]["content"].as_str().unwrap();
    check_definitions(text, &tools);
    assert!(
        text.contains("already_loaded: mcp__fixture__read")
            && text.contains("unavailable: missing")
    );
    assert_eq!(for_request(&live)[1]["content"], text);
    let input = crate::responses::chat_request_to_input(&request);
    assert_eq!(
        input[1],
        json!({"type":"function_call_output","call_id":"load-1","output":text})
    );
    assert_eq!(history[1]["content"], receipt.to_string());
}

#[test]
fn structured_json_is_readable_and_text_payloads_keep_original_spacing() {
    let out = render(
        "mcp__fixture__read",
        json!({"success":true,"content":[{"type":"text","text":"a  b\n    c"}],"structured_content":{"x":{"y":1}}}),
    );
    assert!(out.contains("a  b\n    c\n{\n  \"x\": {\n    \"y\": 1\n  }\n}"));
}
