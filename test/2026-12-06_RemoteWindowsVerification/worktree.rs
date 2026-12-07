use super::*;

#[test]
fn new_gitfile_uses_relative_admin_pointer_and_survives_another_mount_spelling() {
    let temp = Temp::new();
    let root = temp.repo();
    let worktrees = Worktree::new(&root).unwrap();
    let tree = worktrees.prepare_shared(target(json!({"action":"create","branch_name":"portable",
        "start_ref":"HEAD","include_uncommitted":false})), &root).unwrap();
    let marker = fs::read_to_string(tree.directory.join(".git")).unwrap();
    let pointer = marker.trim().strip_prefix("gitdir: ").unwrap();
    assert!(!Path::new(pointer).is_absolute(), "{marker}");
    assert!(!pointer.contains('\\'), "{marker}");
    assert_eq!(git(&tree.directory, &["branch", "--show-current"]), "portable");
    assert_eq!(worktrees.inspect(&tree.directory).unwrap().branch, "portable");
    let relative_tree = tree.directory.strip_prefix(&root).unwrap().to_owned();
    let moved = temp.0.join("another-mount-spelling");
    fs::rename(&root, &moved).unwrap();
    // Windows E:/ and WSL /mnt/e/ are two names for one tree. A relative
    // forward pointer must resolve without the creator's absolute root.
    assert_eq!(git(&moved.join(relative_tree), &["branch", "--show-current"]), "portable");
}

#[test]
fn old_absolute_markers_migrate_only_during_a_writable_switch() {
    let temp = Temp::new();
    let root = temp.repo();
    let native = root.join("native-tree");
    git(&root, &["worktree", "add", "-b", "native", native.to_str().unwrap(), "HEAD"]);
    let marker = native.join(".git");
    let original = fs::read(&marker).unwrap();
    let worktrees = Worktree::new(&root).unwrap();
    let enter = || target(json!({"action":"enter","branch_name":"native"}));
    worktrees.prepare(enter(), &root, "execute", "readonly").unwrap();
    assert_eq!(fs::read(&marker).unwrap(), original);
    worktrees.prepare(enter(), &root, "plan", "approval").unwrap();
    assert_eq!(fs::read(&marker).unwrap(), original);
    worktrees.prepare(enter(), &root, "execute", "approval").unwrap();
    assert!(fs::read_to_string(&marker).unwrap().starts_with("gitdir: ../"));
    assert_eq!(worktrees.inspect(&native).unwrap().branch, "native");
}
