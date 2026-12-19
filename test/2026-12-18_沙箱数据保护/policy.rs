use super::*;
use serde_json::json;

struct Fixture {
    root: PathBuf,
    project: PathBuf,
    data: PathBuf,
    deploy: PathBuf,
    memory: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(uuid::Uuid::new_v4().to_string());
        let project = root.join("project");
        let data = project.join("store/host/data");
        let deploy = root.join("configuration");
        for dir in [&data, &deploy] {
            fs::create_dir_all(dir).unwrap();
        }
        let memory = data
            .join("memory")
            .join(crate::knowledge::workspace_namespace(&project).unwrap());
        for dir in [
            &memory,
            &data.join("asta/archives"),
            &data.join("dream/batches/b1"),
            &data.join("memory/other"),
            &project.join("store/host/logs"),
        ] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("example"), "fixture").unwrap();
        }
        fs::write(data.join("probe"), "fixture").unwrap();
        fs::write(deploy.join("settings"), "fixture").unwrap();
        let f = Self {
            root,
            project,
            data,
            deploy,
            memory,
        };
        f.save(None);
        f
    }
    fn save(&self, allow: Option<bool>) {
        let mut v = json!({"macos_writable_paths":[self.root, self.data, self.deploy],
            "workspaces":{(self.project.to_str().unwrap()):{"writable":[self.data.join("dream/batches")],"readable_extra":[self.data.join("memory/other")]}}});
        if let Some(allow) = allow {
            v[crate::process_runtime::data_guard::SETTING] = json!(allow);
        }
        fs::write(self.deploy.join("host_sandbox_policy.json"), v.to_string()).unwrap();
    }
    fn policy(&self) -> HostPolicy {
        HostPolicy::new(&self.deploy, &self.data).unwrap()
    }
    fn settings(&self) -> Value {
        read_object(&self.deploy.join("host_sandbox_policy.json")).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn defaults_and_restart_keep_requested_and_effective_access_separate() {
    let f = Fixture::new();
    let original = f.policy();
    for path in [
        f.data.join("probe"),
        f.data.join("new/file"),
        f.deploy.clone(),
        f.project.join("store/host/logs/example"),
    ] {
        assert!(original.guard.check(&path).is_err());
    }
    assert!(
        original
            .guard
            .check(&f.project.join("store-two/file"))
            .is_ok()
    );
    let granted = original
        .configured_paths(&f.settings(), &f.project, true)
        .unwrap();
    assert_eq!(
        granted.writable,
        [f.root.to_str().unwrap(), f.memory.to_str().unwrap()]
    );
    assert_eq!(granted.readable, granted.writable);
    assert_eq!(
        original
            .configured_paths(&f.settings(), &f.project, false)
            .unwrap()
            .builtin
            .len(),
        0
    );
    f.save(Some(true));
    assert!(original.guard.check(&f.deploy).is_err());
    let enabled = f.policy();
    assert!(enabled.guard.check(&f.deploy).is_ok());
    f.save(Some(false));
    assert!(enabled.guard.check(&f.deploy).is_ok());
    assert!(f.policy().guard.check(&f.deploy).is_err());
}

#[test]
fn builtins_cannot_be_promoted_and_dream_has_only_its_batch() {
    let f = Fixture::new();
    let mut policy = f.policy();
    let batches = f.data.join("dream/batches");
    let archives = f.data.join("asta/archives");
    let asta = policy.for_assistant(
        &[f.project.clone()],
        &[archives.clone()],
        &[batches.clone()],
    );
    let grants = asta
        .configured_paths(&f.settings(), &f.project, true)
        .unwrap();
    assert_eq!(grants.builtin.get(&archives), Some(&true));
    assert_eq!(grants.builtin.get(&batches), Some(&false));
    assert!(
        !grants
            .writable
            .contains(&batches.to_string_lossy().to_string())
    );
    policy.isolate();
    let batch = batches.join("b1");
    let isolated = policy
        .configured_paths(&f.settings(), &batch, false)
        .unwrap();
    assert_eq!(isolated.readable, [batch.to_str().unwrap()]);
    assert!(isolated.writable.is_empty());
    assert!(
        policy
            .configured_paths(&f.settings(), &f.data, false)
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn aliases_and_replaced_memory_roots_cannot_expand_grants() {
    let f = Fixture::new();
    let p = f.policy();
    let alias = f.project.join("link");
    std::os::unix::fs::symlink(&f.deploy, &alias).unwrap();
    assert!(p.guard.check(&alias.join("not-created")).is_err());
    fs::rename(&f.memory, f.root.join("original")).unwrap();
    std::os::unix::fs::symlink(&f.deploy, &f.memory).unwrap();
    assert!(p.configured_paths(&f.settings(), &f.project, true).is_err());
}

#[test]
fn mount_masks_cover_parent_grants_and_restore_only_the_internal_mount() {
    let f = Fixture::new();
    let p = f.policy();
    let grants = p.configured_paths(&f.settings(), &f.project, true).unwrap();
    assert!(p.guard.check_tree(&f.project).is_err());
    assert!(p.guard.check_tree(&f.project.join("ordinary")).is_ok());
    assert!(
        p.guard
            .check(&f.project.join(".astrion/worktrees/example"))
            .is_ok()
    );
    let masks = p.guard.masks(&f.project, &grants.readable).unwrap();
    assert!(masks.contains(&(f.project.join("store"), true)));
    assert!(masks.contains(&(f.deploy.clone(), true)));
    assert!(!masks.contains(&(f.memory.clone(), true)));
    let base = "/mnt/c/base";
    let private = "/mnt/c/base/store";
    let allowed = "/mnt/c/base/store/data/memory/project";
    let argv = crate::process_runtime::windows_plan::sandbox_argv(
        "distro",
        base,
        base,
        SandboxAccess {
            write: true,
            network: Network::Restricted,
        },
        &["/bin/true"],
        &[allowed.into()],
        &[allowed.into()],
        None,
        &[(private.into(), true)],
    );
    let i = |s: &str| argv.iter().position(|x| x == s).unwrap();
    assert!(i(base) < i(private) && i(private) < i(allowed) && i(allowed) < i("--remount-ro"));
    assert_eq!(argv[i(private) - 1], "--tmpfs");
}

#[test]
fn missing_overlay_never_creates_a_real_mountpoint() {
    let f = Fixture::new();
    let p = f.policy();
    fs::remove_file(f.deploy.join("settings")).unwrap();
    fs::remove_file(f.deploy.join("host_sandbox_policy.json")).unwrap();
    fs::remove_dir(&f.deploy).unwrap();
    assert!(
        p.guard
            .masks(&f.project, &[f.root.to_string_lossy().into_owned()])
            .is_err()
    );
    assert!(!f.deploy.exists());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires the host to launch sandbox-exec outside any enclosing sandbox"]
fn native_seatbelt_enforces_roles_under_a_writable_parent() {
    let f = Fixture::new();
    let run = |policy: &HostPolicy, workspace: &Path, write: bool, main: bool, script: &str| {
        let mut cmd = policy
            .command(
                workspace,
                workspace,
                SandboxAccess {
                    write,
                    network: Network::Restricted,
                },
                ExecutionMode::Sandbox,
                Some(script),
                None,
                main,
                &[],
                &[],
            )
            .unwrap();
        cmd.env("DATA", &f.data)
            .env("DEPLOY", &f.deploy)
            .env("MEMORY", &f.memory);
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{:?}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let p = f.policy();
    run(
        &p,
        &f.project,
        true,
        true,
        r#"
        set -e
        cat "$DATA/probe" && exit 10
        cat "$DEPLOY/settings" && exit 11
        cat "$DATA/../logs/example" && exit 12
        cat "$DATA/memory/other/example" && exit 13
        ls "$DATA" && exit 14
        printf x > "$DATA/new" && exit 15
        rm "$DATA/probe" && exit 16
        mv "$DEPLOY/settings" ./stolen && exit 17
        mv "$PWD" "$PWD-renamed" && exit 18
        mv ./store ./stolen-store && exit 19
        cat "$MEMORY/example"
        printf ok > "$MEMORY/new"
        printf ok > ./ordinary
    "#,
    );
    assert_eq!(fs::read_to_string(f.memory.join("new")).unwrap(), "ok");
    assert_eq!(fs::read_to_string(f.data.join("probe")).unwrap(), "fixture");
    assert!(!f.data.join("new").exists());
    run(
        &p,
        &f.project,
        true,
        false,
        "cat \"$MEMORY/example\" && exit 2; exit 0",
    );
    run(
        &p,
        &f.project,
        false,
        true,
        "cat \"$MEMORY/example\" || exit 2; printf a > \"$MEMORY/new\" && exit 3; exit 0",
    );
    let batches = f.data.join("dream/batches");
    let asta = p.for_assistant(
        &[f.project.clone()],
        &[f.data.join("asta/archives")],
        &[batches.clone()],
    );
    run(
        &asta,
        &f.project,
        true,
        true,
        r#"set -e; printf a > "$DATA/asta/archives/note"; cat "$DATA/dream/batches/b1/example"; printf b > "$DATA/dream/batches/new" && exit 9; exit 0"#,
    );
    let mut dream = f.policy();
    dream.isolate();
    run(
        &dream,
        &batches.join("b1"),
        false,
        false,
        "cat example || exit 2; cat \"$MEMORY/example\" && exit 3; exit 0",
    );
    f.save(Some(true));
    run(
        &p,
        &f.project,
        true,
        true,
        "cat \"$DATA/probe\" && exit 2; exit 0",
    );
    run(
        &f.policy(),
        &f.project,
        true,
        true,
        "cat \"$DATA/probe\" && printf ok > \"$DATA/new\"",
    );
    assert_eq!(fs::read_to_string(f.data.join("new")).unwrap(), "ok");
}
