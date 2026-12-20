#[test]
fn active_evidence_pins_worktree_and_never_inherits_direct_or_write() {
    use crate::process_runtime::{ExecutionMode as ProcessMode, Network};
    let fixture = Fixture::new();
    let mut modes = settings();
    modes.execution_mode = ExecutionMode::Direct;
    modes.permission = PermissionMode::Unrestricted;
    let task = "active-worktree";
    fixture.admit(task, modes);
    let root = fixture.workspace.canonicalize().unwrap();
    let tree = root.join("selected");
    fs::create_dir(&tree).unwrap();
    fixture
        .runtime
        .store()
        .unwrap()
        .tasks
        .get_mut(task)
        .unwrap()
        .execution_root = Some(tree.clone());
    assert!(fixture.runtime.review_evidence(task, &root).is_err());
    let first = evidence::Evidence::for_task(&fixture.runtime, task, &tree).unwrap();
    let second = evidence::Evidence::for_task(&fixture.runtime, task, &tree).unwrap();
    let mut store = fixture.runtime.store().unwrap();
    let scope = first.local_scope(&store).unwrap();
    assert_eq!(scope.owner.workspace, root);
    assert_eq!(scope.execution_root, tree);
    assert!(scope.owner.actor.is_some());
    assert_ne!(
        scope.owner.actor,
        second.local_scope(&store).unwrap().owner.actor
    );
    assert_eq!(scope.mode, ProcessMode::Sandbox);
    assert!(!scope.access.write);
    assert!(matches!(scope.access.network, Network::Restricted));
    store.tasks.get_mut(task).unwrap().execution_root = None;
    assert!(first.local_scope(&store).is_err());
    store.tasks.get_mut(task).unwrap().execution_root = Some(tree);
    store.tasks.get_mut(task).unwrap().cancel_requested = true;
    assert!(second.local_scope(&store).is_err());
}

#[test]
fn active_evidence_requires_authenticated_identity_without_enabling_main_tools() {
    let fixture = Fixture::new();
    let task = "browser-review";
    fixture.admit(task, settings());
    let root = fixture.workspace.canonicalize().unwrap();
    let set_principal = |principal| {
        let mut store = fixture.runtime.store().unwrap();
        let task = store.tasks.get_mut(task).unwrap();
        task.approval = None;
        task.review_principal = principal;
    };
    set_principal(None);
    assert!(fixture.runtime.review_evidence(task, &root).is_err());
    set_principal(Some(ApprovalPrincipal::new("host", "other").unwrap()));
    assert!(fixture.runtime.review_evidence(task, &root).is_err());
    set_principal(Some(ApprovalPrincipal::new("host", "ws").unwrap()));
    let evidence = evidence::Evidence::for_task(&fixture.runtime, task, &root).unwrap();
    let store = fixture.runtime.store().unwrap();
    assert!(task_scope(&store, task).is_err());
    assert!(!evidence.local_scope(&store).unwrap().access.write);
}
