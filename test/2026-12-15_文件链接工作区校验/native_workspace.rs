use super::*;
use crate::native_actions::scope::RootError;
use std::{fs, sync::Mutex};

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Exercise the real handler without launching applications on the test host.
#[derive(Default)]
struct Recorder(Mutex<Vec<PathBuf>>);
impl Platform for Recorder {
    fn open_path(&self, path: &Path) -> io::Result<()> {
        self.0.lock().unwrap().push(path.to_owned());
        Ok(())
    }
    fn has_dialogs(&self) -> bool {
        false
    }
    fn pick_folder(&self, _: &str) -> io::Result<Option<PathBuf>> {
        unreachable!()
    }
    fn save_dialog(&self, _: &str, _: &str) -> io::Result<Option<PathBuf>> {
        unreachable!()
    }
    fn open_url(&self, _: &str) -> io::Result<()> {
        unreachable!()
    }
    fn applications(&self, _: &Path) -> Vec<Application> {
        unreachable!()
    }
    fn open_with(&self, _: &Path, _: &Path) -> io::Result<()> {
        unreachable!()
    }
    fn app_icon(&self, _: &Path) -> io::Result<Vec<u8>> {
        unreachable!()
    }
}

fn fixture() -> (Temp, RegisteredWorkspace, NativeActions, Arc<Recorder>) {
    let dir = Temp(std::env::temp_dir().join(format!("native-{}", uuid::Uuid::new_v4())));
    let root = dir.0.join("项目 files");
    fs::create_dir_all(&root).unwrap();
    let registry = dir.0.join("workspaces.json");
    fs::write(
        &registry,
        json!({"workspaces":[{"id":"ws","path":root}]}).to_string(),
    )
    .unwrap();
    let host = HostCatalog::load(&registry, &dir.0).unwrap().unwrap();
    let workspace = host.by_id("ws").unwrap().clone();
    let data = dir.0.join("data");
    let runtime = Runtime::open(&data).unwrap();
    runtime.bind_workspace("ws", &workspace.path).unwrap();
    let recorder = Arc::new(Recorder::default());
    let native =
        NativeActions::with_platform(runtime, data, || unreachable!(), recorder.clone(), |_| {});
    (dir, workspace, native, recorder)
}

#[tokio::test]
async fn native_registration_and_conversation_open_the_same_file() {
    let (dir, ws, native, recorder) = fixture();
    let root = crate::project_git::path_for_git(&ws.path);
    #[cfg(windows)]
    assert_ne!(root.as_ref(), ws.path.as_path());
    let file = root.join("说明.md");
    fs::write(&file, "hello").unwrap();
    let session = native
        .0
        .runtime
        .create_registered_session(&ws, &json!({}))
        .unwrap();
    let cid = &session["conversation_id"];
    assert!(cid.is_string());
    for payload in [
        json!({"path":"说明.md"}),
        json!({"path":"@worktree/main/说明.md"}),
        json!({"path":file,"conversation_id":cid}),
        json!({"path":file.canonicalize().unwrap(),"conversation_id":cid}),
    ] {
        let response = open_file(
            State(native.0.clone()),
            Extension(ws.clone()),
            RawQuery(None),
            Ok(Json(payload)),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    assert_eq!(*recorder.0.lock().unwrap(), vec![file; 4]);
    fs::write(dir.0.join("outside.md"), "outside").unwrap();
    let scope = native.0.scope(&ws, "").unwrap();
    assert_eq!(
        scope.workspace_file("../outside.md", true),
        Err(FileError::Invalid)
    );
    assert_eq!(
        scope.workspace_file("@worktree/xinvalid/说明.md", true),
        Err(FileError::Origin)
    );
    let other = RegisteredWorkspace {
        path: dir.0.canonicalize().unwrap(),
        ..ws
    };
    let err = native.0.scope(&other, cid.as_str().unwrap()).err().unwrap();
    assert_eq!(err.status, MISSING);
}

#[test]
fn root_io_errors_are_localized_without_exposing_details() {
    let (_dir, ws, native, _) = fixture();
    for (kind, status) in [
        (io::ErrorKind::NotFound, MISSING),
        (io::ErrorKind::PermissionDenied, StatusCode::FORBIDDEN),
        (io::ErrorKind::NotADirectory, StatusCode::CONFLICT),
        (io::ErrorKind::Other, FAILED),
    ] {
        let error = RootError::Resolve(io::Error::new(kind, "internal-only"));
        let result = native.0.root_failure(&ws, error);
        assert_eq!(result.status, status);
        assert!(result.zh.contains("工作区"));
        assert!(result.en.to_lowercase().contains("workspace"));
        assert!(!result.zh.contains("internal-only") && !result.en.contains("internal-only"));
    }
}

#[cfg(windows)]
#[test]
fn windows_git_spelling_preserves_drive_and_unc_roots() {
    for (native, git) in [
        (r"\\?\C:\demo", r"C:\demo"),
        (r"\\?\UNC\server\share\demo", r"\\server\share\demo"),
    ] {
        assert_eq!(
            crate::project_git::path_for_git(Path::new(native)).as_ref(),
            Path::new(git)
        );
    }
}
