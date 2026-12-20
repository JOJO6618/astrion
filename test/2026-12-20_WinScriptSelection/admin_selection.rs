use super::check_args;
use serde_json::json;

#[test]
fn selection_needs_a_bound_window_and_script_is_never_elevated() {
    let target = json!({"pid":12,"id":34,"instance":"12:time:Test"});
    let mut args = json!({
        "session":"astrion-00000000-0000-0000-0000-000000000000", "pid":12, "window_id":34,
        "text":"demo", "occurrence":2, "element_token":"s00000000:1",
        "astrion_guard":{"root":34,"pid":12,"ticks":"time"}
    });
    assert!(check_args("select_text", &args, &target).is_ok());
    assert!(check_args("run_script", &args, &target).is_err());
    for field in ["script", "scope", "path", "screenshot_out_file"] {
        args[field] = json!("desktop");
        assert!(check_args("select_text", &args, &target).is_err());
        args.as_object_mut().unwrap().remove(field);
    }
    args["astrion_guard"]["ticks"] = json!("changed");
    assert!(check_args("select_text", &args, &target).is_err());
    args.as_object_mut().unwrap().remove("astrion_guard");
    assert!(check_args("select_text", &args, &target).is_err());
}
