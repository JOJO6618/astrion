#[test]
fn origins_review_distinguishes_active_automation_from_human_authorization() {
    let item = item();
    let rows = [
        crate::message_origin::initial(&[crate::message_origin::block(
            "workspace_memory",
            "SHOULD_NOT_BE_EVIDENCE",
        )]),
        json!({"role":"user","content":"Review only"}),
        json!({"role":"user","content":"Ask for a change", "metadata":{"source":"asta_dispatch","is_auto_generated":true}}),
        json!({"role":"user","content":"Continue checking", "metadata":{"source":"goal_review","visibility":"compact"}}),
    ];
    let pending = [
        json!({"role":"user","content":"limit the scope", "metadata":{"source":"guidance","pending_delivery":true,"runtime_guidance_original":"limit the scope"}}),
    ];
    let snapshot = super::ReviewSnapshot::capture_from(
        &item,
        "Continue checking",
        "goal_review",
        &rows,
        &pending,
        Some("check"),
    );
    let prompt = &snapshot.prompt;
    assert!(prompt.contains("当前任务触发来源 goal_review"));
    assert!(prompt.contains("自动消息来源 asta_dispatch\n  Ask for a change"));
    assert!(prompt.contains("自动消息来源 goal_review\n  Continue checking"));
    assert_eq!(prompt.matches("Continue checking").count(), 1);
    assert!(!prompt.contains("用户输入\n  Continue checking"));
    assert!(prompt.contains("真人引导（尚未交主模型）\n  limit the scope"));
    assert!(!prompt.contains("SHOULD_NOT_BE_EVIDENCE"));
    let human = super::ReviewSnapshot::capture_from(
        &item,
        "Continue checking",
        "user",
        &rows,
        &pending,
        Some("check"),
    );
    assert_ne!(snapshot.fingerprint(), human.fingerprint());
}
