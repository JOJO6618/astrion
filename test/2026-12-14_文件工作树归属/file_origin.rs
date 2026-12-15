use super::*;
use std::{fs, process::Command};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .env(
            "GIT_CONFIG_GLOBAL",
            crate::project_git::command::NULL_DEVICE,
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@local.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn pinned_files_survive_checkout_switches_but_never_grant_external_access() {
    let scratch = Scratch(std::env::temp_dir().join(format!("origin-{}", uuid::Uuid::new_v4())));
    let workspace = scratch.0.join("project");
    fs::create_dir_all(&workspace).unwrap();
    let workspace = canonicalize(&workspace).unwrap();
    git(&workspace, &["init", "-b", "main"]);
    fs::write(workspace.join("same.md"), "main").unwrap();
    git(&workspace, &["add", "same.md"]);
    git(&workspace, &["commit", "-m", "fixture"]);
    let a = workspace.join(".astrion/worktrees/目录 A");
    let b = workspace.join(".astrion/worktrees/B");
    let external = workspace.parent().unwrap().join("external");
    for (root, text) in [(&a, "A"), (&b, "B"), (&external, "X")] {
        git(
            &workspace,
            &["worktree", "add", "--detach", root.to_str().unwrap()],
        );
        fs::write(root.join("same.md"), text).unwrap();
    }
    let saved = reference(&workspace, &a, "same.md");
    assert_ne!(saved, reference(&workspace, &b, "same.md"));
    for current in [
        Some(a.as_path()),
        Some(b.as_path()),
        Some(workspace.as_path()),
        None,
    ] {
        let target = resolve(&workspace, current, &saved).unwrap();
        assert_eq!(fs::read_to_string(target.file).unwrap(), "A");
    }
    let x = reference(&workspace, &external, "same.md");
    assert!(resolve(&workspace, Some(&external), &x).is_some());
    assert!(resolve(&workspace, Some(&b), &x).is_none());
    assert!(resolve(&workspace, None, &x).is_none());
    assert!(
        resolve(
            &workspace,
            None,
            &format!("{}/../same.md", origin(&workspace, &a))
        )
        .is_none()
    );
    assert!(resolve(&workspace, None, "@worktree/rLi4/same.md").is_none());
    assert!(resolve(&workspace, None, "@worktree/main//etc/passwd").is_none());
    git(
        &workspace,
        &["worktree", "remove", "--force", a.to_str().unwrap()],
    );
    assert!(resolve(&workspace, Some(&b), &saved).is_none());
}
