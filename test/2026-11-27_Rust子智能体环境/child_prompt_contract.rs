use super::*;

#[test]
fn child_prompt_expands_all_fields_and_uses_fixed_access() {
    let root = Path::new("fixture-workspace");
    let scoped = render_environment(SYSTEM_TEMPLATE, root, Access::Workspace, 1_800_000_000.0);
    let direct = render_environment(SYSTEM_TEMPLATE, root, Access::Full, 1_800_000_000.0);
    for text in [&scoped, &direct] {
        for slot in ["{execution_env_section}", "{system_info}", "{current_time}", "{workspace_path}"] {
            assert!(!text.contains(slot), "unexpanded {slot}");
        }
        assert!(text.contains("- 工作区路径: fixture-workspace"));
        assert!(text.contains(&format!("- 系统: {}", std::env::consts::OS)));
        assert!(text.contains("- 当前时间: 2027-"));
    }
    assert!(scoped.contains("沙箱"));
    assert!(direct.contains("宿主机直接执行"));
    assert!(scoped.contains("bash"));
    assert!(direct.contains(if cfg!(windows) { "Windows cmd" } else { "bash" }));
}

#[test]
fn existing_rust_context_repair_keeps_appendices_and_does_not_touch_imports() {
    let mut record = json!({"access_level": "workspace_write", "created_at": 1_800_000_000.0, "rust_owner": "host"});
    let instructions = "你是一个专注的子智能体，负责独立完成分配的任务。\n\n旧版协作说明。";
    let environment = "\n\n{execution_env_section}\n\n# 当前环境\n\n- 工作区路径: {workspace_path}\n- 系统: {system_info}\n- 当前时间: {current_time}\n\n现在开始执行任务。\n";
    let suffix = "\n\n你的名称：fixture\n\nprevious fixed access and memory";
    let saved = format!("{instructions}{environment}{suffix}");
    let root = Path::new("existing");
    let mut context = Context::new(&record, &saved);
    repair_legacy_template(&mut context, root, &record);
    let text = context.document["messages"][0]["content"].as_str().unwrap();
    assert!(text.starts_with(instructions));
    assert!(text.contains("- 工作区路径: existing"));
    assert!(text.ends_with(suffix));
    assert!(context.rewrite_history);

    let rendered = text.to_owned();
    let mut restored = Context::new(&record, &rendered);
    repair_legacy_template(&mut restored, root, &record);
    assert_eq!(restored.document["messages"][0]["content"], rendered);
    assert!(!restored.rewrite_history);

    record.as_object_mut().unwrap().remove("rust_owner");
    let mut imported = Context::new(&record, &saved);
    repair_legacy_template(&mut imported, root, &record);
    assert_eq!(imported.document["messages"][0]["content"], saved);
    assert!(!imported.rewrite_history);
}
