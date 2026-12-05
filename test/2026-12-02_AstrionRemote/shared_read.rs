use super::*;
use astrion_remote_device::ExecutionPolicy;
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_DIRECTORY: AtomicUsize = AtomicUsize::new(0);

struct Fixture {
    base: PathBuf,
    workspace: PathBuf,
    data: PathBuf,
}

impl Fixture {
    fn new(data_inside_workspace: bool) -> Self {
        let base = std::env::temp_dir().join(format!(
            "astrion-shared-read-{}-{}",
            std::process::id(),
            NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        let workspace = base.join("workspace");
        let data = if data_inside_workspace {
            workspace.join("device-data")
        } else {
            base.join("device-data")
        };
        fs::create_dir_all(workspace.join("nested")).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(
            workspace.join("notes.txt"),
            "alpha\nREAD_MARKER_BETA\ngamma\n",
        )
        .unwrap();
        fs::write(workspace.join("nested/child.txt"), "nested child\n").unwrap();
        fs::write(workspace.join("AGENTS.md"), "# Rules\nAGENTS_MARKER\n").unwrap();
        fs::write(workspace.join(".env"), "PRIVATE_ENV_MARKER\n").unwrap();
        fs::write(workspace.join("host_api_token"), "PRIVATE_TOKEN_MARKER\n").unwrap();
        fs::write(
            workspace.join("rundata_settings.json"),
            "{\"secret\":\"PRIVATE_SETTINGS_MARKER\"}\n",
        )
        .unwrap();
        fs::create_dir_all(workspace.join(".ssh")).unwrap();
        fs::write(workspace.join(".ssh/id_ed25519"), "PRIVATE_SSH_MARKER\n").unwrap();
        fs::write(workspace.join("hard-source.txt"), "HARD_SOURCE_MARKER\n").unwrap();
        fs::write(data.join("device-secret.txt"), "DEVICE_SECRET_MARKER\n").unwrap();
        fs::write(base.join("outside.txt"), "OUTSIDE_MARKER\n").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("notes.txt", workspace.join("symlink.txt")).unwrap();
            std::os::unix::fs::symlink("nested", workspace.join("symlink-dir")).unwrap();
            fs::hard_link(
                workspace.join("hard-source.txt"),
                workspace.join("hard-link.txt"),
            )
            .unwrap();
        }
        Self {
            base,
            workspace: workspace.canonicalize().unwrap(),
            data,
        }
    }

    fn call(&self, request: Value) -> io::Result<Value> {
        shared_read(
            &self.workspace,
            &self.data,
            ExecutionPolicy::default(),
            &request,
        )
    }

    fn operation(&self, operation: &str) -> io::Result<Value> {
        self.call(json!({"operation": operation}))
    }

    fn read_request(arguments: Value) -> Value {
        json!({
            "operation": "read_file",
            "arguments": arguments,
            "environment": {"execution_mode": "sandbox", "network_access": "restricted"}
        })
    }

    fn read(&self, arguments: Value) -> Value {
        self.call(Self::read_request(arguments)).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn success(value: &Value) -> &Value {
    assert_eq!(value["success"], true, "expected success: {value}");
    value
}

fn failure(value: &Value) {
    assert_eq!(value["success"], false, "expected failure: {value}");
}

fn assert_private_failure(value: &Value) {
    failure(value);
    assert!(
        value["error"].as_str().is_some_and(|error| {
            error.contains("私密") || error.contains("链接") || error.contains("工作区")
        }),
        "expected a bounded workspace error: {value}"
    );
}

#[test]
fn shared_read_reads_searches_and_extracts_a_real_workspace() {
    let fixture = Fixture::new(false);

    let read = fixture.read(json!({"path": "./notes.txt", "type": "read"}));
    let read = success(&read);
    assert_eq!(read["type"], "read");
    assert_eq!(read["path"], "notes.txt");
    assert!(
        read["content"]
            .as_str()
            .unwrap()
            .contains("READ_MARKER_BETA")
    );
    assert_eq!(read["line_start"], 1);
    assert_eq!(read["line_end"], 3);
    assert_eq!(read["total_lines"], 3);

    let searched = fixture.read(json!({
        "path": "notes.txt",
        "type": "search",
        "query": "read_marker",
        "max_matches": 2,
        "context_before": 0,
        "context_after": 0
    }));
    let searched = success(&searched);
    assert_eq!(searched["type"], "search");
    assert_eq!(searched["actual_matches"], 1);
    assert_eq!(searched["matches"][0]["hits"], json!([2]));
    assert!(
        searched["matches"][0]["snippet"]
            .as_str()
            .unwrap()
            .contains("READ_MARKER_BETA")
    );

    let extracted = fixture.read(json!({
        "path": "notes.txt",
        "type": "extract",
        "segments": [{"label": "head", "start_line": 1, "end_line": 2}]
    }));
    let extracted = success(&extracted);
    assert_eq!(extracted["type"], "extract");
    assert_eq!(extracted["segment_count"], 1);
    assert_eq!(extracted["segments"][0]["label"], "head");
    assert!(
        extracted["segments"][0]["content"]
            .as_str()
            .unwrap()
            .contains("READ_MARKER_BETA")
    );

    let info = fixture.operation("workspace_info").unwrap();
    let info = success(&info);
    assert!(
        info["agents_md"]
            .as_str()
            .unwrap()
            .contains("AGENTS_MARKER")
    );
    assert_eq!(info["policy"], json!(ExecutionPolicy::default()));

    let policy = fixture.operation("workspace_policy").unwrap();
    assert_eq!(
        success(&policy)["policy"],
        json!(ExecutionPolicy::default())
    );
}

#[test]
fn shared_read_requires_a_relative_workspace_path() {
    let fixture = Fixture::new(false);
    let absolute = fixture.workspace.join("notes.txt");
    for path in [
        absolute.to_string_lossy().into_owned(),
        "../outside.txt".to_owned(),
        "nested/../notes.txt".to_owned(),
        "/etc/passwd".to_owned(),
    ] {
        let error = fixture
            .call(Fixture::read_request(json!({"path": path, "type": "read"})))
            .unwrap_err();
        assert!(
            error.to_string().contains("relative workspace path"),
            "unexpected error for {path:?}: {error}"
        );
    }

    let relative = fixture.read(json!({"path": "nested/child.txt", "type": "read"}));
    assert!(
        success(&relative)["content"]
            .as_str()
            .unwrap()
            .contains("nested child")
    );
}

#[test]
fn shared_read_rejects_private_files_and_inside_device_data() {
    let fixture = Fixture::new(false);
    for path in [
        ".env",
        "host_api_token",
        "rundata_settings.json",
        ".ssh/id_ed25519",
    ] {
        let denied = fixture.read(json!({"path": path, "type": "read"}));
        assert_private_failure(&denied);
        let encoded = serde_json::to_string(&denied).unwrap();
        assert!(!encoded.contains("PRIVATE_"));
        assert!(!encoded.contains("PRIVATE_SETTINGS_MARKER"));
    }

    let nested = Fixture::new(true);
    let denied = nested.read(json!({"path": "device-data/device-secret.txt", "type": "read"}));
    assert_private_failure(&denied);
    assert!(
        !serde_json::to_string(&denied)
            .unwrap()
            .contains("DEVICE_SECRET_MARKER")
    );
    assert!(
        success(&nested.read(json!({"path": "notes.txt", "type": "read"})))["content"]
            .as_str()
            .unwrap()
            .contains("READ_MARKER_BETA")
    );

    let outside = Fixture::new(false);
    assert!(
        outside
            .call(Fixture::read_request(json!({
                "path": "../device-data/device-secret.txt",
                "type": "read"
            })))
            .is_err()
    );
}

#[test]
fn shared_read_rejects_a_workspace_located_inside_device_data() {
    let root = std::env::temp_dir().join(format!(
        "astrion-shared-read-data-root-{}-{}",
        std::process::id(),
        NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed)
    ));
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).unwrap();
    fs::write(workspace.join("notes.txt"), "READ_MARKER_BETA\n").unwrap();
    let error = shared_read(
        &workspace.canonicalize().unwrap(),
        &root,
        ExecutionPolicy::default(),
        &Fixture::read_request(json!({"path": "notes.txt", "type": "read"})),
    )
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn shared_read_rejects_symlinks_and_hardlinks() {
    use std::os::unix::fs::MetadataExt;

    let fixture = Fixture::new(false);
    for path in ["symlink.txt", "symlink-dir/child.txt"] {
        let denied = fixture.read(json!({"path": path, "type": "read"}));
        assert_private_failure(&denied);
        assert!(
            !serde_json::to_string(&denied)
                .unwrap()
                .contains("READ_MARKER_BETA")
        );
    }

    assert!(
        fs::metadata(fixture.workspace.join("hard-source.txt"))
            .unwrap()
            .nlink()
            > 1
    );
    let denied = fixture.read(json!({"path": "hard-link.txt", "type": "read"}));
    assert_private_failure(&denied);
    assert!(
        !serde_json::to_string(&denied)
            .unwrap()
            .contains("HARD_SOURCE_MARKER")
    );
}

#[test]
fn shared_read_direct_environment_requires_device_policy() {
    let fixture = Fixture::new(false);
    let direct_request = json!({
        "operation": "read_file",
        "arguments": {"path": "notes.txt", "type": "read"},
        "environment": {"execution_mode": "direct", "network_access": "restricted"}
    });
    let error = fixture.call(direct_request.clone()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);

    let allowed = ExecutionPolicy {
        allow_direct: true,
        ..ExecutionPolicy::default()
    };
    let value = shared_read(&fixture.workspace, &fixture.data, allowed, &direct_request).unwrap();
    assert!(
        success(&value)["content"]
            .as_str()
            .unwrap()
            .contains("READ_MARKER_BETA")
    );
}

#[test]
fn shared_media_reads_bounded_chunks_with_a_whole_file_checksum() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use ring::digest::{SHA256, digest};
    let fixture = Fixture::new(true);
    let chunk = crate::tools::shared_media::CHUNK;
    let content = vec![13u8; chunk + 137];
    fs::write(fixture.workspace.join("sample.png"), &content).unwrap();
    let read = |path: &str, offset: usize| fixture.call(json!({"operation":"view_image","arguments":{"path":path},"environment":{"execution_mode":"sandbox","network_access":"restricted"},"offset":offset}));
    let first = read("sample.png", 0).unwrap();
    let second = read("sample.png", chunk).unwrap();
    assert_eq!(first["sha256"], STANDARD.encode(digest(&SHA256, &content)));
    assert_eq!(STANDARD.decode(first["bytes"].as_str().unwrap()).unwrap(), content[..chunk]);
    assert_eq!(STANDARD.decode(second["bytes"].as_str().unwrap()).unwrap(), content[chunk..]);
    assert!(read("sample.png", 1).is_err());
    fs::write(fixture.data.join("private.png"), b"private").unwrap();
    for path in ["device-data/private.png", "../sample.png", "notes.txt"] {
        assert!(read(path, 0).is_err());
    }
}

#[test]
fn shared_git_reports_only_changes_in_the_shared_repository() {
    use std::process::Command;
    let fixture = Fixture::new(true);
    let root = fixture.workspace.canonicalize().unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["add", "notes.txt", "device-data/device-secret.txt"],
        vec!["-c", "user.name=test", "-c", "user.email=test@example.test", "-c", "commit.gpgsign=false", "commit", "-qm", "fixture"],
    ] {
        assert!(Command::new("git").current_dir(&root).args(args).status().unwrap().success());
    }
    fs::write(root.join("notes.txt"), "public change\n").unwrap();
    fs::write(root.join("device-data/device-secret.txt"), "private change\n").unwrap();
    let read = |root: &std::path::Path, operation| shared_read(root, &fixture.data,
        ExecutionPolicy::default(), &json!({"operation":operation, "options":{}})).unwrap();
    assert_eq!(read(&root, "git_summary")["data"]["has_git"], true);
    let response = read(&root, "git_diff");
    let diff = &success(&response)["data"];
    assert!(diff["project_path"].is_null());
    assert_eq!(diff["files"].as_array().unwrap().len(), 1);
    assert_eq!(diff["files"][0]["path"], "notes.txt");
    assert!(diff.to_string().contains("public change"));
    assert!(!diff.to_string().contains("private change"));
    assert_eq!(diff["incomplete"], true);
    assert_eq!(read(&root.join("nested"), "git_diff")["data"]["has_git"], false);
}
