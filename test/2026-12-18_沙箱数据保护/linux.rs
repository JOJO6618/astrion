use super::*;

#[test]
fn overlays_are_scoped_and_never_replace_the_workspace_or_attachments() {
    let mut plan = request();
    plan.reads.push("/home/dev".into());
    plan.hidden_paths
        .insert("/home/dev/.astrion/astrion".into(), true);
    plan.hidden_paths
        .insert("/home/dev/.astrion/rundata_settings.json".into(), false);
    plan.validate().unwrap();
    let serialized = serde_json::to_value(Request::Run(plan)).unwrap();
    let Request::Run(mut plan) = serde_json::from_value(serialized).unwrap() else {
        panic!()
    };
    assert_eq!(plan.hidden_paths.len(), 2);
    for name in [
        "/home/dev/project",
        "/outside",
        "/proc",
        "/home/dev/reference/../x",
    ] {
        plan.hidden_paths.insert(name.into(), true);
        assert!(plan.validate().is_err());
        plan.hidden_paths.remove(name);
    }
    plan.workspace_only = false;
    plan.workspace_write_root = None;
    plan.exact_files
        .insert("/home/dev/.astrion/astrion/item".into(), [1, 2]);
    assert!(plan.validate().is_err());
}

#[test]
fn old_strict_request_shape_does_not_silently_drop_overlays() {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct Legacy {
        workspace: String,
        cwd: String,
        reads: Vec<String>,
        writes: Vec<String>,
        readonly: bool,
        workspace_only: bool,
        network: Network,
        argv: Vec<String>,
        env: BTreeMap<String, String>,
        umask: u32,
        workspace_write_root: Option<String>,
    }
    let mut plan = request();
    let plain = serde_json::to_value(&plan).unwrap();
    assert!(plain.get("hidden_paths").is_none());
    assert!(serde_json::from_value::<Legacy>(plain).is_ok());
    plan.hidden_paths
        .insert("/home/dev/project/private".into(), true);
    plan.validate().unwrap();
    assert!(serde_json::from_value::<Legacy>(serde_json::to_value(&plan).unwrap()).is_err());
    plan.hidden_paths
        .insert("/home/dev/project/private/inner".into(), true);
    assert!(plan.validate().is_err());
}
