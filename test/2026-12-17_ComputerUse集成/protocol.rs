use super::*;
#[test]
fn only_desktop_actions_on_wire() {
    let spec = schema();
    assert_eq!(spec["function"]["name"], "computer_use");
    assert_eq!(
        ACTIONS
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        30
    );
    for action in ACTIONS {
        let declared = spec["function"]["parameters"]["properties"]["action"]["enum"].as_array().unwrap().contains(&json!(action));
        assert_eq!(valid(&json!({"action":action,"arguments":{}})), declared);
        assert_eq!(declared, !cfg!(windows) || !matches!(action, "virtual_display" | "run_script" | "select_text"));
    }
    for action in [
        "takeover",
        "return_control",
        "end_session",
        "record",
        "allow",
        "kill_app",
        "browser_call",
    ] {
        assert!(!valid(&json!({"action":action,"arguments":{}})));
    }
}
#[test]
fn reject_wrapped_authority() {
    for input in [
        json!({"action":"click","arguments":{},"delivery":"auto"}),
        json!({"action":"click","arguments":[],"delivery":"foreground"}),
        json!({"action":"click","arguments":{},"workspace":"other"}),
        json!({"action":"status"}),
    ] {
        assert!(!valid(&input));
    }
}
