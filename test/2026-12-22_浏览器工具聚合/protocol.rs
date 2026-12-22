use super::*;
use crate::runtime::{
    native_browser::protocol,
    tool_call_stream::{ToolCallStream, ToolStreamEvent},
    tool_loading,
};

fn call(id: &str, args: Value) -> Value {
    json!({"id":id,"type":"function","function":{"name":"browser_use","arguments":args.to_string()}})
}

#[test]
fn browser_use_all_actions_match_driver_skill_and_remote() {
    let samples = json!({
        "tabs":{"action":"close","tab_id":"t2"}, "navigate":{"action":"reload"},
        "snapshot":{}, "find":{"text":"fixture"}, "take_screenshot":{"full_page":true},
        "click":{"target":"e1","element":"button","modifiers":["Meta"]},
        "hover":{"target":"e1","element":"button"}, "scroll":{"amount":32},
        "drag":{"start_target":"e1","start_element":"a","end_target":"e2","end_element":"b"},
        "type":{"target":"e1","element":"query","text":"abc"}, "press_key":{"key":"Enter"},
        "fill_form":{"fields":[{"target":"e1","element":"query","type":"textbox","value":"abc"}]},
        "select_option":{"target":"e2","element":"select","values":["first"]},
        "wait_for":{"time":0.1}, "handle_dialog":{"accept":false}, "file_upload":{"paths":[]},
        "drop":{"target":"e4","element":"input","data":{"text/plain":"a"}}, "downloads":{},
        "evaluate":{"function":"() => document.title"}, "fill_saved_login":{"password_target":"e2"},
        "console_messages":{}, "network_requests":{}, "network_request":{"id":3}, "emulate_media":{}
    });
    let remote = Runtime::remote_browser_schemas();
    assert_eq!(remote, vec![protocol::definition()]);
    let spec = &remote[0]["function"];
    assert_eq!(spec["name"], "browser_use");
    let actions = spec["parameters"]["properties"]["action"]["enum"]
        .as_array()
        .unwrap();
    assert_eq!(actions.len(), 24);
    let skill = include_str!("../../agentskills/browser-use/SKILL.md");
    let mut calls = Vec::new();
    for (action, args) in samples.as_object().unwrap() {
        assert!(actions.contains(&json!(action)));
        assert!(skill.contains(&format!("| `{action}` |")));
        let envelope = json!({"action":action,"arguments":args,"intent":"test"});
        let (name, params) = protocol::resolve_declared(&remote, &envelope).unwrap();
        assert_eq!(name, format!("browser_{action}"));
        assert_eq!(params["intent"], "test");
        let row = call(action, envelope);
        assert_eq!(tool_loading::target_name(&row).as_deref(), Some(name));
        calls.push(row);
    }
    let message = json!({"role":"assistant","tool_calls":calls});
    let decoded = validated_calls(
        &message,
        &mut HashSet::new(),
        None,
        &remote,
        |_, _| panic!(),
    )
    .unwrap();
    let mut display = message.clone();
    tool_loading::project_calls_for_display(&mut display);
    for (index, item) in decoded.iter().enumerate() {
        assert!(item.browser && item.error.is_none());
        let projected = &display["tool_calls"][index]["function"];
        assert_eq!(projected["name"], item.name);
        assert_eq!(
            serde_json::from_str::<Value>(projected["arguments"].as_str().unwrap()).unwrap(),
            item.arguments
        );
        assert_eq!(
            message["tool_calls"][index]["function"]["name"],
            "browser_use"
        );
    }
    let mut old: Vec<Value> = serde_json::from_str(include_str!(
        "../../core/main_terminal_parts/tools_definition/browser_tools.json"
    ))
    .unwrap();
    let mut new = remote.clone();
    for schema in old.iter_mut().chain(&mut new) {
        crate::runtime::tool_intent::configure_schema(schema, true);
    }
    let size = |v: &[Value]| serde_json::to_string(v).unwrap().chars().count();
    println!(
        "browser definitions {} -> {} characters",
        size(&old),
        size(&new)
    );
    assert!(size(&new) * 10 < size(&old));
    crate::runtime::tool_intent::configure_schema(&mut new[0], false);
    assert!(
        new[0]["function"]["parameters"]["properties"]
            .get("intent")
            .is_none()
    );
}

#[test]
fn browser_use_bad_calls_are_isolated_and_never_become_tools() {
    let specs = vec![protocol::definition()];
    let invalid = [
        json!({"action":"run_command","arguments":{}}),
        json!({"action":"help","arguments":{}}),
        json!({"action":"click","arguments":{"target":"e1"}}),
        json!({"action":"tabs","arguments":{"action":"close"}}),
        json!({"action":"navigate","arguments":{"url":"x","action":"back"}}),
        json!({"action":"snapshot","arguments":"{}"}),
        json!({"action":"snapshot","arguments":{"intent":"x"}}),
        json!({"action":"snapshot","arguments":{"depth":1.5}}),
        json!({"action":"fill_form","arguments":{"fields":[{"type":"checkbox"}]}}),
        json!({"action":"drop","arguments":{"target":"e1","element":"a","data":{"text/plain":false}}}),
        json!({"action":"snapshot","arguments":{},"delivery":"foreground"}),
    ];
    let mut calls: Vec<_> = invalid
        .into_iter()
        .enumerate()
        .map(|(i, v)| call(&i.to_string(), v))
        .collect();
    let good = json!({"action":"navigate","arguments":{"url":"https://example.com","action":null}});
    assert!(protocol::resolve_declared(&[], &good).is_err());
    calls.push(call("last", good));
    let batch = validated_calls(
        &json!({"tool_calls":calls}),
        &mut HashSet::new(),
        None,
        &specs,
        |_, _| panic!(),
    )
    .unwrap();
    assert!(
        batch[..batch.len() - 1].iter().all(|item| !item.browser
            && item.error.as_ref().unwrap()["error_code"] == "invalid_arguments")
    );
    let last = batch.last().unwrap();
    assert_eq!(last.name, "browser_navigate");
    assert_eq!(last.arguments, json!({"url":"https://example.com"}));
}

#[test]
fn browser_use_stream_reads_only_outer_action_and_replays_legacy() {
    let mut stream = ToolCallStream::default();
    let push = |stream: &mut ToolCallStream, arguments: &str| {
        stream.push(crate::chat::ToolCallDelta {
            index: 0,
            id: "a",
            name: "browser_use",
            arguments,
        })
    };
    assert!(
        push(
            &mut stream,
            r#"{"arguments":{"action":"list"},"action":"ta"#
        )
        .is_empty()
    );
    let events = push(
        &mut stream,
        r#"{"arguments":{"action":"list"},"action":"tabs"}"#,
    );
    assert!(matches!(&events[..], [ToolStreamEvent::Preparing{name,..}] if name=="browser_tabs"));
    let mut legacy = json!({"tool_calls":[{"id":"a","function":{"name":"browser_take_screenshot","arguments":"{}"}}]});
    let saved = legacy.clone();
    tool_loading::project_calls_for_display(&mut legacy);
    assert_eq!(legacy, saved);
    let mut wrapped = json!({"id":"b","function":{"name":"call_loaded_tool","arguments":{"tool_name":"browser_use","arguments":{"action":"take_screenshot","arguments":{}}}}});
    assert_eq!(
        tool_loading::target_name(&wrapped).as_deref(),
        Some("browser_take_screenshot")
    );
    wrapped["function"]["arguments"]["arguments"]["action"] = json!("unknown");
    assert!(tool_loading::target_name(&wrapped).is_none());
}
