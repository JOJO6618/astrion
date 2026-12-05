//! Isolation regression for workspace source IDs reused after deletion.
//!
//! A deleted registration may be recreated with the same workspace ID and the
//! same absolute path.  Remote grants are keyed by the registration UUID, not
//! by that reusable ID/path pair, so the second registration must get a fresh
//! source ID and keep it stable across reads.

use astrion_headless::workspace_catalog::manage::WorkspaceRegistry;
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

fn fixture_root() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "astrion-workspace-source-{}-{nonce}",
        std::process::id()
    ))
}

#[test]
fn deletion_then_same_path_recreation_gets_a_new_remote_source_id() {
    let root = fixture_root();
    let resources = root.join("resources");
    let catalog_path = root.join("config").join("host_workspaces.json");
    let workspace = root.join("shared-project");
    fs::create_dir_all(&resources).unwrap();
    fs::create_dir_all(workspace.parent().unwrap()).unwrap();

    let registry = WorkspaceRegistry::new(catalog_path, resources);
    let created = registry
        .create(workspace.to_str().unwrap(), "Shared", false)
        .unwrap();
    assert!(created.details["created"].as_bool().unwrap_or(false));
    let workspace_id = created.catalog.workspaces[0].id.clone();
    let first_source = registry
        .remote_source_id(&workspace_id, &workspace)
        .unwrap();
    assert!(uuid::Uuid::parse_str(&first_source).is_ok());

    registry.delete(&workspace_id).unwrap();
    assert!(registry.load().unwrap().workspaces.is_empty());

    // Reuse both the display ID and the exact path.  The new registration is
    // a different source even though it is indistinguishable by ID/path.
    let recreated = registry
        .create(workspace.to_str().unwrap(), "Shared", false)
        .unwrap();
    assert!(recreated.details["created"].as_bool().unwrap_or(false));
    assert_eq!(recreated.catalog.workspaces[0].id, workspace_id);
    assert_eq!(recreated.catalog.workspaces[0].path, workspace);
    let second_source = registry
        .remote_source_id(&workspace_id, &workspace)
        .unwrap();
    assert_ne!(first_source, second_source);
    assert!(uuid::Uuid::parse_str(&second_source).is_ok());

    // The UUID is persisted on the registration and is stable on later reads.
    let reopened = WorkspaceRegistry::new(
        root.join("config").join("host_workspaces.json"),
        root.join("resources"),
    );
    assert_eq!(
        reopened
            .remote_source_id(&workspace_id, &workspace)
            .unwrap(),
        second_source
    );

    let _ = fs::remove_dir_all(root);
}
