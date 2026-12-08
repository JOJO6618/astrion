//! Responses 协议层：工具参数归属、无法归属的碎片、incomplete、refusal。
//!
//! 这些语义在 Python 阶段是「猜最后一个工具」或「忽略未知事件」，Rust 侧收紧了：
//! 归属要么可证（item_id 与 output_index 互相印证），要么报 `malformed_tool_call`
//! 并终止，不再静默落到上一个工具；`response.incomplete` 是带 reason 的终止错误；
//! refusal 只做内部记账，不得混进正文/推理/工具参数。
//!
//! 因为和 legacy 夹具的语义本来就分叉（夹具是 Python oracle 生成的），这些用例
//! 只能直接钉 Rust 契约，由 `responses_contract.rs` 用 `#[path] mod` 挂载执行。

use astrion_headless::responses::{ResponsesApiError, ResponsesSseParser};
use serde_json::{Value, json};

fn push(parser: &mut ResponsesSseParser, event: Value) -> Result<Vec<Value>, ResponsesApiError> {
    parser.push_data(&event.to_string()).map(super::without_display_metadata)
}

fn added(index: usize, id: &str, name: &str) -> Value {
    json!({
        "choices": [{"index": 0, "delta": {"tool_calls": [{
            "index": index,
            "id": format!("call-{id}"),
            "type": "function",
            "function": {"name": name, "arguments": ""},
        }]}}],
    })
}

fn arguments(index: usize, value: &str) -> Value {
    json!({
        "choices": [{"index": 0, "delta": {"tool_calls": [{
            "index": index,
            "function": {"arguments": value},
        }]}}],
    })
}

fn open(
    parser: &mut ResponsesSseParser,
    index: usize,
    id: &str,
    name: &str,
    output_index: Option<u64>,
) {
    let mut event = json!({
        "type": "response.output_item.added",
        "item": {"type": "function_call", "id": id, "call_id": format!("call-{id}"), "name": name},
    });
    if let Some(output) = output_index {
        event["output_index"] = json!(output);
    }
    assert_eq!(
        push(parser, event).expect("opening a tool call must succeed"),
        vec![added(index, id, name)],
    );
}

fn argument_delta(fields: Value) -> Value {
    let mut event = json!({"type": "response.function_call_arguments.delta"});
    for (key, value) in fields.as_object().expect("delta fields must be an object") {
        event[key] = value.clone();
    }
    event
}

fn call_done(id: &str, output_index: Option<u64>) -> Value {
    let mut event = json!({
        "type": "response.output_item.done",
        "item": {"type": "function_call", "id": id},
    });
    if let Some(output) = output_index {
        event["output_index"] = json!(output);
    }
    event
}

fn completed_chunk(reason: &str) -> Value {
    json!({"choices": [{"index": 0, "delta": {}, "finish_reason": reason}]})
}

// --- 归属成功 ---------------------------------------------------------------

#[test]
fn tool_arguments_follow_item_id_across_interleaved_calls() {
    let mut parser = ResponsesSseParser::default();
    open(&mut parser, 0, "one", "inspect", None);
    open(&mut parser, 1, "two", "empty", None);
    // 碎片交叉乱序、只带 item_id：只能进各自的缓冲。
    for (id, delta) in [("two", "{\"b\":"), ("one", "{\"a\":"), ("two", "2}"), ("one", "1}")] {
        assert_eq!(
            push(&mut parser, argument_delta(json!({"item_id": id, "delta": delta}))).unwrap(),
            Vec::<Value>::new(),
            "{id}",
        );
    }
    // done 逆序到达，参数仍按各自的 item 落位。
    assert_eq!(
        push(&mut parser, call_done("two", None)).unwrap(),
        vec![arguments(1, "{\"b\":2}")],
    );
    assert_eq!(
        push(&mut parser, call_done("one", None)).unwrap(),
        vec![arguments(0, "{\"a\":1}")],
    );
}

#[test]
fn tool_arguments_follow_output_index_when_deltas_omit_item_id() {
    let mut parser = ResponsesSseParser::default();
    open(&mut parser, 0, "one", "inspect", Some(3));
    open(&mut parser, 1, "two", "empty", Some(7));
    // 只带 output_index 的碎片：按登记的 output_index 归属。
    for (output, delta) in [(7, "{\"b\":2}"), (3, "{\"a\":1}")] {
        assert_eq!(
            push(&mut parser, argument_delta(json!({"output_index": output, "delta": delta})))
                .unwrap(),
            Vec::<Value>::new(),
            "{output}",
        );
    }
    // item_id 与 output_index 互相印证时同样接受。
    assert_eq!(
        push(
            &mut parser,
            argument_delta(json!({"item_id": "one", "output_index": 3, "delta": ""})),
        )
        .unwrap(),
        Vec::<Value>::new(),
    );
    assert_eq!(
        push(&mut parser, call_done("one", Some(3))).unwrap(),
        vec![arguments(0, "{\"a\":1}")],
    );
    assert_eq!(
        push(&mut parser, call_done("two", Some(7))).unwrap(),
        vec![arguments(1, "{\"b\":2}")],
    );
}

#[test]
fn sole_open_call_absorbs_fragments_without_identifiers() {
    let mut parser = ResponsesSseParser::default();
    open(&mut parser, 0, "one", "inspect", None);
    // 只有一个工具时归属无歧义，保持宽容（网关常省略 item_id）。
    assert_eq!(
        push(&mut parser, argument_delta(json!({"delta": "{\"a\":1}"}))).unwrap(),
        Vec::<Value>::new(),
    );
    assert_eq!(
        push(&mut parser, call_done("one", None)).unwrap(),
        vec![arguments(0, "{\"a\":1}")],
    );
}

// --- 歧义与无归属碎片 -------------------------------------------------------

fn no_calls(_: &mut ResponsesSseParser) {}

fn one_call(parser: &mut ResponsesSseParser) {
    open(parser, 0, "one", "inspect", Some(0));
}

fn two_calls(parser: &mut ResponsesSseParser) {
    open(parser, 0, "one", "inspect", Some(0));
    open(parser, 1, "two", "empty", Some(1));
}

#[test]
fn unattributable_fragments_are_rejected_instead_of_guessed() {
    let cases: [(&str, fn(&mut ResponsesSseParser), Value); 5] = [
        ("no call open", no_calls, argument_delta(json!({"delta": "{}"}))),
        // 两个工具都开着又不带标识：不得落到最后打开的那个（旧实现的猜测行为）。
        ("two calls, no identifier", two_calls, argument_delta(json!({"delta": "{}"}))),
        ("unknown item id", one_call, argument_delta(json!({"item_id": "ghost", "delta": "{}"}))),
        ("unknown output index", one_call, argument_delta(json!({"output_index": 9, "delta": "{}"}))),
        ("item id and output index disagree", two_calls,
         argument_delta(json!({"item_id": "one", "output_index": 1, "delta": "{}"}))),
    ];
    for (name, setup, fragment) in cases {
        let mut parser = ResponsesSseParser::default();
        setup(&mut parser);
        let error = push(&mut parser, fragment).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("malformed_tool_call"), "{name}");
        assert!(error.message.contains("cannot identify tool call"), "{name}: {error}");
        // 归属失败是终止态：EOF 与后续事件都返回同一错误，不再继续猜测。
        assert_eq!(parser.finish(), Err(error.clone()), "{name}");
        assert_eq!(
            push(&mut parser, json!({"type": "response.completed"})),
            Err(error),
            "{name}",
        );
    }
}

#[test]
fn duplicate_tool_identifiers_are_rejected() {
    let cases: [(&str, Value, &str); 2] = [
        (
            "duplicate item id",
            json!({"type": "response.output_item.added",
                   "item": {"type": "function_call", "id": "one", "name": "inspect"}}),
            "duplicate tool item ID",
        ),
        (
            "duplicate output index",
            json!({"type": "response.output_item.added", "output_index": 0,
                   "item": {"type": "function_call", "id": "two", "name": "empty"}}),
            "duplicate tool output index",
        ),
    ];
    for (name, event, message) in cases {
        let mut parser = ResponsesSseParser::default();
        open(&mut parser, 0, "one", "inspect", Some(0));
        let error = push(&mut parser, event).unwrap_err();
        assert_eq!(error.code.as_deref(), Some("malformed_tool_call"), "{name}");
        assert!(error.message.contains(message), "{name}: {error}");
    }
}

// --- incomplete -------------------------------------------------------------

#[test]
fn incomplete_response_is_a_terminal_error_with_its_reason() {
    let cases = [
        (
            json!({"type": "response.incomplete",
                   "response": {"status": "incomplete",
                                "incomplete_details": {"reason": "max_output_tokens"}}}),
            "max_output_tokens",
        ),
        (json!({"type": "response.incomplete"}), "unspecified"),
    ];
    for (event, reason) in cases {
        let mut parser = ResponsesSseParser::default();
        assert_eq!(
            push(&mut parser, json!({"type": "response.output_text.delta", "delta": "partial"}))
                .unwrap(),
            vec![json!({"choices": [{"index": 0, "delta": {"content": "partial"}}]})],
        );
        let error = push(&mut parser, event).unwrap_err();
        // 不能退化成“断流”（stream_incomplete），也不能继续接收事件。
        assert_eq!(error.code.as_deref(), Some("response_incomplete"), "{error}");
        assert!(error.message.contains(reason), "{error}");
        assert_eq!(parser.finish(), Err(error.clone()));
        assert_eq!(
            push(&mut parser, json!({"type": "response.completed"})),
            Err(error),
        );
    }
}

// --- refusal ----------------------------------------------------------------

#[test]
fn refusal_fragments_never_become_visible_chunks() {
    let mut parser = ResponsesSseParser::default();
    let mut events = [("I can't", "delta"), (" help", "delta"), ("I can't help", "done")]
        .into_iter()
        .map(|(text, kind)| {
            json!({"type": format!("response.refusal.{kind}"),
                   "item_id": "m", "content_index": 0, "refusal": text, "delta": text})
        })
        .collect::<Vec<_>>();
    events.push(json!({"type": "response.completed", "response": {"usage": {}}}));
    for event in events {
        let chunks = push(&mut parser, event).unwrap();
        // 中间事件不产出 chunk；completed 只产出收尾 chunk。
        assert!(chunks.len() <= 1, "{chunks:?}");
        for chunk in chunks {
            assert_eq!(chunk["choices"], completed_chunk("stop")["choices"], "{chunk}");
            // refusal 只做内部记账：不得混进正文、推理或工具参数片段。
            assert!(!chunk.to_string().contains("help"), "{chunk}");
        }
    }
    assert_eq!(parser.finish(), Ok(()));
}

#[test]
fn refusal_output_parts_do_not_leak_and_odd_values_still_complete() {
    let mut parser = ResponsesSseParser::default();
    // refusal.done 的值不是字符串时不 panic，也不产出正文。
    assert_eq!(
        push(&mut parser, json!({"type": "response.refusal.done", "refusal": 7})).unwrap(),
        Vec::<Value>::new(),
    );
    let chunks = push(
        &mut parser,
        json!({"type": "response.completed", "response": {
            "output": [{"type": "message", "id": "m",
                        "content": [{"type": "refusal", "refusal": "nope"}]}],
            "usage": {},
        }}),
    )
    .unwrap();
    assert_eq!(chunks.len(), 1, "{chunks:?}");
    assert_eq!(chunks[0]["choices"], completed_chunk("stop")["choices"]);
    assert!(!chunks[0].to_string().contains("nope"), "{}", chunks[0]);
    assert!(parser.reasoning_items().is_empty());
}
