use super::*;

#[test]
fn a_missing_write_reply_is_uncertain_but_an_explicit_rejection_is_final() {
    let write = json!({"operation":"update_project_memory"});
    let lost = || io::Error::new(io::ErrorKind::TimedOut, "reply timed out");
    let uncertain = bound_reply(&write, Err(lost())).unwrap();
    assert_eq!(uncertain["success"], false);
    assert_eq!(uncertain["error_code"], "remote_outcome_unknown");
    let rejected = json!({"success":false, "error_code":"permission_denied"});
    assert_eq!(bound_reply(&write, Ok(rejected.clone())).unwrap(), rejected);
    assert!(bound_reply(&json!({"operation":"read_file"}), Err(lost())).is_err());
}
