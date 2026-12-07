#[tokio::test]
async fn remote_review_local_executor_stays_readonly_in_direct_tasks_and_checks_scope() {
    let fixture = Fixture::new();
    let mut modes = settings();
    modes.execution_mode = ExecutionMode::Direct;
    fixture.admit("evidence-task", modes);
    let item = {
        let mut store = fixture.runtime.store().unwrap();
        store.process_resources.configure(&fixture.dir.join("deploy"), &fixture.dir.join("data")).unwrap();
        let (scope, _) = task_scope(&store,"evidence-task").unwrap();
        let mut request = write_request("notes.txt");
        request.approval_type = ApprovalType::DirectExecution;
        store.approvals.create(&scope,&request,PermissionMode::AutoApproval,false).unwrap()
    };
    fs::write(fixture.workspace.join("marker.txt"),"TARGET_EVIDENCE").unwrap();
    let evidence = evidence::Evidence::new(&fixture.runtime,&item).unwrap();
    let result = crate::workflows::ReviewEvidence::run(&evidence,&fixture.workspace,"pwd; cat marker.txt").await;
    assert_eq!(result["success"],true,"{result}");
    let output = result["output"].as_str().unwrap();
    assert!(output.contains("TARGET_EVIDENCE"),"{result}");
    assert!(output.contains(fixture.workspace.to_str().unwrap()),"{result}");
    let result = crate::workflows::ReviewEvidence::run(&evidence,&fixture.workspace,"printf denied > forbidden.txt").await;
    assert!(!fixture.workspace.join("forbidden.txt").exists(),"{result}");
    let other = fixture.workspace.join("other"); fs::create_dir(&other).unwrap();
    fixture.runtime.store().unwrap().tasks.get_mut("evidence-task").unwrap().execution_root = Some(other);
    let result = crate::workflows::ReviewEvidence::run(&evidence,&fixture.workspace,"pwd").await;
    assert_eq!(result["success"],false,"{result}");
}

#[tokio::test]
async fn remote_browser_approval_uses_selected_mode_and_rejects_changed_binding() {
    let fixture = Fixture::new();
    let mut modes = settings(); modes.permission = PermissionMode::AutoApproval;
    fixture.admit("browser-task",modes);
    let binding: astrion_remote_device::session::Binding = serde_json::from_value(json!({
        "id":uuid::Uuid::new_v4(),"source":"source","relay":"https://relay.test","controller":"controller",
        "target":{"device":"B","fingerprint":"key-b","share":"share","device_name":"B","name":"project"},
        "public_key":"key","grant_id":null,"policy":{},"environment":{"execution_mode":"sandbox","network_access":"restricted"}
    })).unwrap();
    let mut store = fixture.runtime.store().unwrap();
    let (scope,_) = task_scope(&store,"browser-task").unwrap();
    let device = astrion_remote_device::identity::DeviceStore::open(&store.data_dir.join("remote-device")).unwrap();
    device.save_binding_for_conversation("ws",scope.conversation_id(),&binding).unwrap();
    let request = ToolRequest {
        tool_name:"browser_evaluate".into(),tool_call_id:"evaluate".into(),
        arguments:json!({"function":"() => document.title"}).as_object().unwrap().clone(),
        preview:json!({"remote_source":{"device":"B","workspace":"project","binding":binding.id},"browser_url":"https://example.com/path"}).as_object().unwrap().clone(),
        approval_type:ApprovalType::BrowserAction,browser_site:Some("example.com".into()),
    };
    let item=create_process_approval(&mut store,"browser-task",&request).unwrap();
    assert!(item.requirements.auto_review_required());
    assert!(!item.requirements.human_approval_required());
    let snapshot=capture(&store,&item,&[]).unwrap();
    let mut changed=binding.clone(); changed.worktree=Some(".astrion/worktrees/other".into());
    device.save_binding_for_conversation("ws",scope.conversation_id(),&changed).unwrap();
    assert!(capture(&store,&item,&[]).is_err());
    let _=snapshot;
    store.tasks.get_mut("browser-task").unwrap().approval.as_mut().unwrap().permission=PermissionMode::Approval;
    device.save_binding_for_conversation("ws",scope.conversation_id(),&binding).unwrap();
    let item=create_process_approval(&mut store,"browser-task",&request).unwrap();
    assert!(!item.requirements.auto_review_required());
    assert!(item.requirements.human_approval_required());
}
