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
    let workspace = workspace.canonicalize().unwrap();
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

#[test]
fn changing_a_registration_path_never_transfers_an_existing_publication() {
    let root = fixture_root();
    fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let config = root.join("catalog.json");
    let registry = WorkspaceRegistry::new(config.clone(), root.clone());
    let first = root.join("first");
    let second = root.join("second");
    fs::create_dir_all(&second).unwrap();
    let created = registry.create(first.to_str().unwrap(), "First", false).unwrap();
    let id = &created.catalog.workspaces[0].id;
    registry.set_remote_shared(id, &first, "paired", true).unwrap();
    let original = fs::read(&config).unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&original).unwrap();
    changed["workspaces"][0]["path"] = serde_json::json!(second);
    fs::write(&config, serde_json::to_vec(&changed).unwrap()).unwrap();
    assert!(registry.load().unwrap().remote_share(id, "paired").is_none());
    registry.set_remote_shared(id, &second, "paired", false).unwrap();
    let disabled: serde_json::Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    assert!(disabled["workspaces"][0]["remote_enabled_for"].is_null());
    assert!(registry.set_remote_shared(id, &second, "paired", true).unwrap().catalog.remote_share(id,"paired").is_some());
    fs::remove_dir_all(root).unwrap();
}
