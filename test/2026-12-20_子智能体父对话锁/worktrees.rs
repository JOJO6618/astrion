use super::*;

#[test]
fn another_parents_independent_checkout_stays_reserved_during_switch() {
    let mut fixture = Fixture::new();
    let mut request = args("owner", "workspace_write");
    request["worktree"] = create_target("reserved", false);
    let created = fixture.create(request, None).unwrap();
    let directory = &created["worktree"]["directory"];
    assert!(directory.is_string());
    fixture.parent.conversation_id = OTHER.into();
    fixture
        .create(args("visitor", "workspace_write"), None)
        .unwrap();
    let (id, _) = fixture.record("visitor");
    let (sender, _receiver) = watch::channel(Stop::Continue);
    fixture
        .children
        .parent_state(OTHER)
        .unwrap()
        .lock()
        .unwrap()
        .workers
        .insert(id.clone(), sender);
    let mut context = Context::load(&fixture.children.registry, &id).unwrap();
    context.document["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "role":"assistant","tool_calls":[{"id":"enter-reserved"}]
        }));
    let error = fixture
        .children
        .switch_child_worktree(
            &fixture.parent,
            &id,
            &mut context,
            "enter-reserved",
            tools::ENTER,
            &json!({"target":{"action":"enter","directory":directory}}),
        )
        .err()
        .expect("another parent already owns this checkout");
    assert!(error.contains("另一子智能体占用"), "{error}");
    assert_ne!(fixture.record("visitor").1["execution_root"], *directory);
}
