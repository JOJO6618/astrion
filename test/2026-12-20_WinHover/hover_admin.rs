use super::check_args;
use serde_json::json;

#[test]
fn hover_requires_scoped_point_and_bounded_timing() {
    let target = json!({"pid":12,"id":34,"instance":"12:time:Test"});
    let mut args = json!({
        "session":"astrion-00000000-0000-0000-0000-000000000000", "pid":12, "window_id":34,
        "delivery_mode":"background", "x":-20, "y":10,
        "astrion_guard":{"root":34,"pid":12,"ticks":"time","hover_ms":500,"motion_ms":175,
            "points":[{"root":34,"pid":12,"x":-20,"y":10}]}
    });
    assert!(check_args("move_cursor", &args, &target).is_ok());
    for (key, value) in [("motion_ms", json!(600)), ("hover_ms", json!(5001)),
        ("ticks", json!("other")), ("root", json!(1)), ("points", json!([]))] {
        let mut changed = args.clone();
        changed["astrion_guard"][key] = value;
        assert!(check_args("move_cursor", &changed, &target).is_err());
    }
    args.as_object_mut().unwrap().remove("pid");
    args.as_object_mut().unwrap().remove("window_id");
    args["scope"] = json!("desktop");
    assert!(check_args("move_cursor", &args, &target).is_err());
    args["delivery_mode"] = json!("foreground");
    assert!(check_args("move_cursor", &args, &target).is_ok());
    args["x"] = json!(0);
    assert!(check_args("move_cursor", &args, &target).is_err());
}
