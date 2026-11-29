use super::{json, notice_message};

#[test]
fn background_notice_includes_command_id_in_text_and_metadata() {
    let row = json!({"command_id":"fixture","command":"pwd","return_code":0,
        "status":"completed","output":"workspace\n"});
    let message = notice_message(&row, 0.0, false);
    assert_eq!(message["content"], "[系统通知|background_command]\n[后台 run_command 完成][id=fixture]\nworkspace");
    assert_eq!(message["message_id"], "background_notice_fixture");
    assert_eq!(message["metadata"]["message_id"], message["message_id"]);
    assert_eq!(message["metadata"]["command_id"], "fixture");
    assert_eq!(message["role"], "user");
    assert_eq!(message["metadata"]["starts_work"], false);
    assert_eq!(message["metadata"]["message_source"], "background_command");
}

#[test]
fn localizes_the_title_and_marks_missing_output() {
    let row = json!({"command_id":"fixture","status":"timeout","output":""});
    assert_eq!(notice_message(&row, 0.0, true)["content"],
        "[系统通知|background_command]\n[Background run_command finished][id=fixture]\n[no_output]");
}
