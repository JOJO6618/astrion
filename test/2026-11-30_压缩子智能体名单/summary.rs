use super::{Fixture, SubAgents, migrate_legacy};

#[test]
fn compression_summary_keeps_children_that_can_continue() {
    let fixture = Fixture::new();
    fixture.write_registry(&[
        fixture.record("sub_idle", "conv_shared", 0, "idle", "Idle", 1),
        fixture.record("sub_stopped", "conv_shared", 0, "stopped", "Stopped", 2),
        fixture.record("sub_ended", "conv_shared", 0, "terminated", "Ended", 3),
        fixture.record("sub_other", "conv_other", 0, "terminated", "Other", 4),
    ]);
    assert_eq!(migrate_legacy(&fixture.data).unwrap(), 4);

    let running = fixture.record("sub_running", "conv_shared", 0, "running", "Running", 5);
    let agents = SubAgents::new(&fixture.data, fixture.runtime.clone())
        .with_live_records(move |_, _| Ok(vec![running.clone()]));
    let workspace = &fixture.workspaces[0];
    let mut names = agents.names_for_summary(workspace, "conv_shared").unwrap();
    names.sort();
    assert_eq!(names, ["Idle", "Running", "Stopped"]);

    let names = agents.names_for_summary(workspace, "conv_other").unwrap();
    assert!(names.is_empty());
}
