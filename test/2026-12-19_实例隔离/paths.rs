use super::*;
use crate::process_runtime::{ExecutionMode, Network, SandboxAccess, policy::HostPolicy};
use serde_json::json;

struct Profiles(PathBuf);
impl Profiles {
    fn new() -> Self {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(uuid::Uuid::new_v4().to_string());
        for name in ["astrion-desktop", "astrion", "remote"] {
            let instance = root.join(".astrion").join(name);
            for sub in ["host/data", "config", "host/logs", "profile"] {
                let dir = instance.join(sub);
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("probe"), name).unwrap();
            }
            fs::write(
                instance.join("config/host_sandbox_policy.json"),
                json!({
                    "macos_writable_paths": [root, instance.join("host/data")]
                })
                .to_string(),
            )
            .unwrap();
        }
        fs::write(root.join("shared-settings.json"), "shared").unwrap();
        fs::create_dir_all(root.join("shared-logs/archive")).unwrap();
        fs::write(root.join("shared-logs/archive/probe"), "shared log").unwrap();
        Self(root)
    }
    fn policy(&self, own: &Path) -> HostPolicy {
        let deploy = own.join("config");
        let data = own.join("host/data");
        let mut policy = HostPolicy::new(&deploy, &data).unwrap();
        policy.guard = Arc::new(
            DataGuard::load(
                &data,
                &deploy,
                &[
                    own,
                    &own.join("host/logs"),
                    &own.join("profile"),
                    &self.0.join("shared-settings.json"),
                    &self.0.join("shared-logs"),
                ],
            )
            .unwrap(),
        );
        policy
    }
}
impl Drop for Profiles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn only_active_roots_and_shared_files_are_hidden() {
    let fixture = Profiles::new();
    let shared = fixture.0.join("shared-settings.json");
    let logs = fixture.0.join("shared-logs");
    for (mine, other) in [
        ("astrion-desktop", "astrion"),
        ("astrion", "astrion-desktop"),
    ] {
        let own = fixture.0.join(".astrion").join(mine);
        let peer = fixture.0.join(".astrion").join(other);
        let policy = fixture.policy(&own);
        assert!(policy.guard.check(&shared).is_err());
        assert!(policy.guard.check(&logs.join("archive/probe")).is_err());
        assert!(policy.guard.check(&logs.join("new/file")).is_err());
        for relative in [
            "host/data/probe",
            "host/logs/probe",
            "profile/probe",
            "config/probe",
            "new/file",
        ] {
            assert!(policy.guard.check(&own.join(relative)).is_err());
            assert!(policy.guard.check(&peer.join(relative)).is_ok());
        }
        let masks = policy.guard.masks(&fixture.0, &[]).unwrap();
        assert_eq!(masks.len(), 3);
        assert!(masks.contains(&(own.clone(), true)));
        assert!(masks.contains(&(shared.clone(), false)));
        assert!(masks.contains(&(logs.clone(), true)));
        assert!(policy.guard.check_tree(&peer).is_ok());
        assert!(
            policy
                .guard
                .check_tree(&fixture.0.join(".astrion/remote"))
                .is_ok()
        );
        // Check the exact startup set. Do not touch any real user profile.
        assert!(
            policy
                .guard
                .roots()
                .all(|path| path == shared || path == logs || path.starts_with(&own))
        );
    }
}

#[test]
fn explicit_root_does_not_claim_siblings_of_a_separately_configured_data_directory() {
    let fixture = Profiles::new();
    let data = fixture.0.join(".astrion/astrion/host/data");
    let profile = fixture.0.join(".astrion/astrion-desktop");
    let guard = DataGuard::load(&data, &profile.join("config"), &[&profile]).unwrap();
    assert!(guard.check(&data.join("probe")).is_err());
    assert!(guard.check(&profile.join("probe")).is_err());
    assert!(
        guard
            .check(&fixture.0.join(".astrion/astrion/host/logs/probe"))
            .is_ok()
    );
    assert!(
        guard
            .check(&fixture.0.join(".astrion/astrion/config/probe"))
            .is_ok()
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires native Seatbelt outside an enclosing sandbox"]
fn native_seatbelt_only_protects_the_requesting_instance() {
    let fixture = Profiles::new();
    for (mine, other) in [
        ("astrion-desktop", "astrion"),
        ("astrion", "astrion-desktop"),
    ] {
        let own = fixture.0.join(".astrion").join(mine);
        let peer = fixture.0.join(".astrion").join(other);
        let policy = fixture.policy(&own);
        let script = r#"
            set -e
            for part in host/data host/logs profile config; do
                cat "$OWN/$part/probe" && exit 10
                printf denied > "$OWN/$part/create" && exit 11
                test "$(cat "$PEER/$part/probe")" = "$EXPECTED"
                printf granted > "$PEER/$part/copied-by-peer"
            done
            cat shared-settings.json && exit 12
            printf denied > shared-settings.json && exit 13
            cat shared-logs/archive/probe && exit 14
            printf denied > shared-logs/archive/new && exit 15
            cat .astrion/remote/host/data/probe
        "#;
        let out = policy
            .command(
                &fixture.0,
                &fixture.0,
                SandboxAccess {
                    write: true,
                    network: Network::None,
                },
                ExecutionMode::Sandbox,
                Some(script),
                None,
                true,
                &[],
                &[],
            )
            .unwrap()
            .env("OWN", &own)
            .env("PEER", &peer)
            .env("EXPECTED", other)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        for part in ["host/data", "host/logs", "profile", "config"] {
            assert!(!own.join(part).join("create").exists());
            assert_eq!(
                fs::read_to_string(peer.join(part).join("copied-by-peer")).unwrap(),
                "granted"
            );
        }
        assert!(!fixture.0.join("shared-logs/archive/new").exists());
        assert_eq!(
            fs::read_to_string(fixture.0.join("shared-settings.json")).unwrap(),
            "shared"
        );
    }
}
