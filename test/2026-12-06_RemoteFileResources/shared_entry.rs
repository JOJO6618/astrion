use super::*;

#[test]
fn main_entry_pair_preserves_remote_share_boundary_and_portable_marker() {
    let temp = Temp::new();
    let repo = temp.repo();
    let service = Worktree::new(&repo).unwrap();
    let created = service.prepare(
        target(json!({"action":"create","branch_name":"inside-pair","start_ref":"HEAD","include_uncommitted":false})),
        &repo, "execute", "approval",
    ).unwrap();
    let pair = target(json!({"action":"enter","branch_name":"inside-pair","directory":created.directory}));
    let entered = service.prepare_shared(pair, &repo).unwrap();
    assert_eq!(entered.directory, created.directory);
    assert_eq!(entered.branch, "inside-pair");
    let marker = fs::read_to_string(entered.directory.join(".git")).unwrap();
    assert!(marker.starts_with("gitdir: ../"), "{marker}");
    assert!(service.prepare_shared(
        target(json!({"action":"enter","branch_name":"main","directory":created.directory})), &repo,
    ).is_err());
    let outside = temp.0.join("outside-pair");
    git(&repo, &["worktree", "add", "-b", "outside-pair", outside.to_str().unwrap()]);
    assert!(service.prepare_shared(
        target(json!({"action":"enter","branch_name":"outside-pair","directory":outside})), &repo,
    ).is_err());
}
