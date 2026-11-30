use super::*;
use crate::worktree::tools::{ENTER, EXIT, definitions};

fn session() -> Value {
    json!({"tool_loading":{"enabled":true,"deferred_set":[ENTER,EXIT],"loaded":[ENTER],"promoted":[]}})
}

#[test]
fn accepts_only_a_complete_object_and_preserves_nested_text() {
    let args =
        json!({"target":{"content":"```json\n{}\n```", "intent":"business"},"intent":"ignored"});
    let expected = json!({"target":args["target"],"intent":"outer"});
    for payload in [
        args.clone(),
        json!(args.to_string()),
        json!(format!("```json\n{args}\n```")),
        json!(format!("```\r\n{args}\r\n```")),
    ] {
        assert_eq!(
            dispatch::unpack(&json!({"arguments":payload,"intent":"outer"})).unwrap(),
            expected
        );
    }
    for payload in [
        json!(true),
        json!("[]"),
        json!("{} extra"),
        json!("```json\n{}"),
        json!("```json\n{}\n```\n```json\n{}\n```"),
        json!("```python\n{}\n```"),
    ] {
        assert!(dispatch::unpack(&json!({"arguments":payload})).is_err());
    }
}

#[test]
fn dispatch_checks_current_scope_and_inner_shapes() {
    let state = State::parse(&session()["tool_loading"]).unwrap();
    let specs = definitions(false);
    let envelope =
        json!({"intent":"enter","arguments":{"target":{"action":"enter","branch_name":"feature"}}});
    assert!(dispatch::resolve(Some(&state), &specs, ENTER, &envelope).is_ok());
    assert!(dispatch::resolve(Some(&state), &[], ENTER, &envelope).is_err());
    assert!(dispatch::resolve(Some(&state), &specs, EXIT, &envelope).is_err());
    for target in [CALL, NAME, "run_command"] {
        assert!(dispatch::resolve(Some(&state), &specs, target, &envelope).is_err());
    }
    let bad = json!({"intent":"enter","arguments":{"target":"{\"action\":\"enter\"}"}});
    assert!(
        dispatch::resolve(Some(&state), &specs, ENTER, &bad).unwrap_err()["error"]
            .as_str()
            .unwrap()
            .contains("arguments.target")
    );
}

#[test]
fn old_session_keeps_stub_until_first_compression_and_promotes_monotonically() {
    let mut meta = session();
    meta["tool_loading"]
        .as_object_mut()
        .unwrap()
        .shift_remove("promoted");
    let specs = definitions(false);
    let old = State::parse(&meta["tool_loading"]).unwrap();
    assert!(!old.indirect(ENTER));
    assert_eq!(
        old.schemas(&specs, true)[0]["function"]["parameters"]["properties"],
        json!({})
    );
    promote(&mut meta);
    let mut state = State::parse(&meta["tool_loading"]).unwrap();
    let before = state.schemas(&specs, false);
    assert_eq!(before[0], specs[0]);
    assert_eq!(meta["tool_loading"]["pending"], json!([EXIT]));
    let receipt = state.load(&json!({"tool_names":[EXIT]}), &specs);
    assert_eq!(receipt["loaded_now"], json!([EXIT]));
    assert_eq!(state.schemas(&specs, false), before);
    meta["tool_loading"] = state.value();
    promote(&mut meta);
    promote(&mut meta);
    assert_eq!(meta["tool_loading"]["promoted"], json!([ENTER, EXIT]));
    assert_eq!(
        State::parse(&meta["tool_loading"])
            .unwrap()
            .schemas(&specs, true),
        specs
    );
}
