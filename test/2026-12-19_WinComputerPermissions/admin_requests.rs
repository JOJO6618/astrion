use super::check_args;
use serde_json::{json, Value};

fn window() -> (Value, Value) {
    (
        json!({"session":"astrion-00000000-0000-0000-0000-000000000000", "pid":12,"window_id":34}),
        json!({"pid":12,"id":34,"instance":"12:time:Test"}),
    )
}

#[test]
fn only_window_tools_without_file_output() {
    let (mut args, target) = window();
    for name in [
        "get_window_state",
        "click",
        "type_text",
        "scroll",
        "press_key",
        "drag",
    ] {
        assert!(check_args(name, &args, &target).is_ok());
    }
    for name in [
        "kill_app",
        "launch_app",
        "run_script",
        "clipboard_write",
        "get_desktop_state",
    ] {
        assert!(check_args(name, &args, &target).is_err());
    }
    args["screenshot_out_file"] = json!("forbidden");
    assert!(check_args("get_window_state", &args, &target).is_err());
}

#[test]
fn no_target_override() {
    let (mut args, target) = window();
    args["window_id"] = json!(35);
    assert!(check_args("click", &args, &target).is_err());
    args["target"] = json!({"kind":"desktop"});
    assert!(check_args("click", &args, &target).is_err());
}

#[test]
fn desktop_requires_scoped_guard() {
    let (base, target) = window();
    let mut args =
        json!({"session":base["session"],"scope":"desktop","delivery_mode":"foreground"});
    assert!(check_args("click", &args, &target).is_err());
    args["astrion_guard"] = json!({"pid":12,"root":34,"points":[{"root":34,"pid":12}]});
    assert!(check_args("click", &args, &target).is_ok());
    args["astrion_guard"]["points"][0]["root"] = json!(35);
    assert!(check_args("click", &args, &target).is_err());
}
