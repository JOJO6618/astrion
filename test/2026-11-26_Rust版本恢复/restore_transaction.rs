use std::{cell::Cell, collections::HashSet, fs};

use serde_json::json;

use super::super::{actor, actor_restore};
use super::*;
use crate::{project_git::runner::Git, runtime::Runtime};

const WORKSPACE: &str = "restore_transaction";
const CONVERSATION: &str = "conv_restore_transaction";
const CHILD: &str = "sub_test";
const MANIFEST: &str = "conv_restore_transaction/manifest.json";

struct Fixture {
    directory: PathBuf,
    workspace: PathBuf,
    other: PathBuf,
    runtime: Runtime,
    marker: Dir,
    records: Dir,
}

impl Fixture {
    fn new() -> Self {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../test/2026-11-26_Rust版本恢复")
            .join(format!("fixture_{}", Uuid::new_v4().simple()));
        fs::create_dir(&directory).unwrap();
        let directory = directory.canonicalize().unwrap();
        let workspace = directory.join("workspace");
        let other = directory.join("other-root");
        let data = directory.join("data");
        fs::create_dir(&workspace).unwrap();
        fs::create_dir(&other).unwrap();
        let runtime = Runtime::open(&data).unwrap();
        runtime.bind_workspace(WORKSPACE, &workspace).unwrap();
        let raw = json!({"id":CONVERSATION,"title":"before","messages":[],"metadata":{"project_path":workspace,"work_mode":"execute","permission_mode":"approval","versioning":{"enabled":true}}});
        runtime
            .store()
            .unwrap()
            .persist(WORKSPACE, LegacyDocument::from_value(raw).unwrap(), true)
            .unwrap();
        let records = files::child(&open_data_directory(&data).unwrap(), "save", true)
            .unwrap()
            .unwrap();
        let marker = files::child(&records, CONVERSATION, true).unwrap().unwrap();
        files::write(&marker, "manifest.json", b"full").unwrap();
        for root in [&workspace, &other] {
            fs::write(root.join("same.txt"), b"before").unwrap();
        }
        Self {
            directory,
            workspace,
            other,
            runtime,
            marker,
            records,
        }
    }

    fn document(&self) -> LegacyDocument {
        self.runtime
            .store()
            .unwrap()
            .read(WORKSPACE, CONVERSATION)
            .unwrap()
    }

    fn main_transaction(&self) -> (Transaction<'_>, LegacyDocument) {
        let before = self.document().into_raw();
        let mut after = before.clone();
        after["title"] = json!("after");
        let document = LegacyDocument::from_value(after).unwrap();
        let mut tx = Transaction::new(
            &self.marker,
            &self.records,
            WORKSPACE,
            CONVERSATION,
            None,
            Some(&before),
            &document,
        )
        .unwrap();
        tx.enable_report(&self.workspace).unwrap();
        (tx, document)
    }

    fn child_transaction(&self) -> Transaction<'_> {
        let mut tx =
            Transaction::new_child(&self.marker, &self.records, WORKSPACE, CONVERSATION, CHILD)
                .unwrap();
        tx.enable_report(&self.workspace).unwrap();
        tx
    }

    fn plan_change(&self, tx: &mut Transaction<'_>, root: &Path, goal: &[u8]) {
        let current = capture(&open_data_directory(root).unwrap(), "same.txt", true)
            .unwrap()
            .unwrap();
        let target = FileState::workspace(goal.to_vec(), current.mode);
        tx.change_checked_root(root, "same.txt", Some(current), Some(target))
            .unwrap();
    }

    fn recover(
        &self,
        authorize: impl Fn(&str, Option<&str>, &Path, &str) -> Result<(), RuntimeError>,
        applied: impl Fn(&str, &str, &str) -> Result<bool, RuntimeError>,
    ) -> Result<(), RuntimeError> {
        super::super::integration::recover_pending_authorized(
            &self.runtime.store().unwrap(),
            WORKSPACE,
            CONVERSATION,
            authorize,
            applied,
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn multi_root_restore_and_records_commit_with_recovery_report() {
    let fixture = Fixture::new();
    let (mut tx, document) = fixture.main_transaction();
    fixture.plan_change(&mut tx, &fixture.workspace, b"main restored");
    fixture.plan_change(&mut tx, &fixture.other, b"other restored");
    tx.put(MANIFEST, b"cropped".to_vec()).unwrap();
    tx.stage().unwrap();
    let report = tx
        .commit(&fixture.runtime.store().unwrap(), document)
        .unwrap();
    assert_eq!(report.files.len(), 2);
    assert_eq!(report.files[0].root, fixture.workspace);
    assert_eq!(report.files[1].root, fixture.other);
    assert_eq!(report.files[1].status, "restored");
    assert_eq!(
        fs::read(fixture.workspace.join("same.txt")).unwrap(),
        b"main restored"
    );
    assert_eq!(
        fs::read(fixture.other.join("same.txt")).unwrap(),
        b"other restored"
    );
    assert_eq!(
        files::read(&fixture.marker, "manifest.json")
            .unwrap()
            .unwrap(),
        b"cropped"
    );
    assert_eq!(fixture.document().raw()["title"], "after");
    let path = report.report_path.unwrap();
    assert!(path.starts_with(&format!(".astrion/rewind/{CONVERSATION}/")));
    let saved: Value =
        serde_json::from_slice(&fs::read(fixture.workspace.join(path)).unwrap()).unwrap();
    assert_eq!(saved["files"].as_array().unwrap().len(), 2);
    assert_eq!(
        saved["recovery"][1]["before"]["bytes"],
        STANDARD.encode(b"before")
    );
    assert_eq!(
        saved["recovery"][1]["target"]["bytes"],
        STANDARD.encode(b"other restored")
    );
    assert!(pending(&fixture.marker).unwrap().is_none());
}

#[test]
fn commit_rechecks_every_root_and_persists_conflicts_without_partial_restore() {
    let fixture = Fixture::new();
    let (mut tx, document) = fixture.main_transaction();
    fixture.plan_change(&mut tx, &fixture.workspace, b"main restored");
    fixture.plan_change(&mut tx, &fixture.other, b"before");
    tx.put(MANIFEST, b"cropped".to_vec()).unwrap();
    tx.stage().unwrap();
    fs::write(fixture.other.join("same.txt"), b"outside edit").unwrap();
    let bad = tx
        .commit(&fixture.runtime.store().unwrap(), document)
        .unwrap_err();
    assert_eq!(bad.error.status, 409);
    let report = bad.report.unwrap();
    assert_eq!(report.files[0].status, "ready");
    assert_eq!(report.files[1].status, "conflict");
    assert!(report.files[1].reason.is_some());
    let saved: Value = serde_json::from_slice(
        &fs::read(fixture.workspace.join(report.report_path.unwrap())).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["status"], "conflict");
    assert!(saved["recovery"].is_null());
    assert_eq!(
        fs::read(fixture.workspace.join("same.txt")).unwrap(),
        b"before"
    );
    assert_eq!(
        fs::read(fixture.other.join("same.txt")).unwrap(),
        b"outside edit"
    );
    assert_eq!(
        files::read(&fixture.marker, "manifest.json")
            .unwrap()
            .unwrap(),
        b"full"
    );
    assert_eq!(fixture.document().raw()["title"], "before");
    assert!(pending(&fixture.marker).unwrap().is_none());
}

#[test]
fn transaction_refuses_replaced_root_and_planning_report_preserves_items() {
    let fixture = Fixture::new();
    let (mut tx, document) = fixture.main_transaction();
    fixture.plan_change(&mut tx, &fixture.other, b"restored");
    let old = fixture.directory.join("moved-root");
    fs::rename(&fixture.other, &old).unwrap();
    fs::create_dir(&fixture.other).unwrap();
    fs::write(fixture.other.join("same.txt"), b"before").unwrap();
    let bad = tx
        .commit(&fixture.runtime.store().unwrap(), document)
        .unwrap_err();
    assert_eq!(bad.error.status, 409);
    assert!(
        bad.report.unwrap().files[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("identity")
    );
    for root in [&fixture.other, &old] {
        assert_eq!(fs::read(root.join("same.txt")).unwrap(), b"before");
    }
    let report = write_preflight_report(
        &fixture.workspace,
        CONVERSATION,
        vec![RestoreFile {
            root: fixture.other.clone(),
            path: "same.txt".into(),
            status: "blocked".into(),
            reason: Some("permission denied".into()),
        }],
    )
    .unwrap();
    let saved: Value = serde_json::from_slice(
        &fs::read(fixture.workspace.join(report.report_path.unwrap())).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["files"][0]["status"], "blocked");
    assert_eq!(saved["files"][0]["reason"], "permission denied");
}

#[test]
fn child_publish_uses_same_token_for_rollback_and_never_publishes_main_document() {
    let fixture = Fixture::new();
    let mut tx = fixture.child_transaction();
    fixture.plan_change(&mut tx, &fixture.other, b"child restored");
    tx.put(MANIFEST, b"cropped".to_vec()).unwrap();
    let token = tx.journal.token().unwrap().simple().to_string();
    let before = fixture.document().into_raw();
    let did_check = Cell::new(false);
    let result = tx.commit_child(
        &fixture.runtime.store().unwrap(),
        |id| {
            assert_eq!(id, token);
            assert_eq!(
                fs::read(fixture.other.join("same.txt")).unwrap(),
                b"child restored"
            );
            assert_eq!(
                files::read(&fixture.marker, "manifest.json")
                    .unwrap()
                    .unwrap(),
                b"cropped"
            );
            Err(RuntimeError::new(409, "simulated child CAS conflict"))
        },
        |actor, id| {
            assert_eq!(actor, CHILD);
            assert_eq!(id, token);
            did_check.set(true);
            Ok(false)
        },
    );
    assert_eq!(result.unwrap_err().error.status, 409);
    assert!(did_check.get());
    assert_eq!(fixture.document().into_raw(), before);
    assert_eq!(fs::read(fixture.other.join("same.txt")).unwrap(), b"before");
    assert_eq!(
        files::read(&fixture.marker, "manifest.json")
            .unwrap()
            .unwrap(),
        b"full"
    );
    assert!(pending(&fixture.marker).unwrap().is_none());
}

#[test]
fn interrupted_child_replay_reauthorizes_each_path_and_uses_archive_commit_state() {
    for committed in [false, true] {
        let fixture = Fixture::new();
        let mut tx = fixture.child_transaction();
        fixture.plan_change(&mut tx, &fixture.workspace, b"child workspace");
        fixture.plan_change(&mut tx, &fixture.other, b"child other");
        tx.put(MANIFEST, b"cropped".to_vec()).unwrap();
        let token = tx.journal.token().unwrap().simple().to_string();
        let final_report = tx.journal.report().unwrap().unwrap().path();
        tx.interrupt_after(if committed { 3 } else { 1 }).unwrap();
        assert!(!fixture.workspace.join(&final_report).exists());
        let denied = fixture.recover(
            |source, actor, root, path| {
                assert_eq!(
                    (source, actor, path),
                    (CONVERSATION, Some(CHILD), "same.txt")
                );
                if root == fixture.other {
                    Err(RuntimeError::new(409, "historical root denied"))
                } else {
                    Ok(())
                }
            },
            |_, _, _| panic!("denied root cannot reach archive check"),
        );
        assert_eq!(denied.unwrap_err().status, 409);
        assert!(pending(&fixture.marker).unwrap().is_some());
        assert_eq!(
            fs::read(fixture.workspace.join("same.txt")).unwrap(),
            b"child workspace"
        );
        assert!(
            super::super::integration::recover_pending(
                &fixture.runtime.store().unwrap(),
                WORKSPACE,
                CONVERSATION
            )
            .is_err()
        );
        fixture
            .recover(
                |_, _, _, _| Ok(()),
                |source, actor, id| {
                    assert_eq!((source, actor, id), (CONVERSATION, CHILD, token.as_str()));
                    Ok(committed)
                },
            )
            .unwrap();
        assert_eq!(
            fs::read(fixture.workspace.join("same.txt")).unwrap(),
            if committed {
                b"child workspace".as_slice()
            } else {
                b"before"
            }
        );
        assert_eq!(
            files::read(&fixture.marker, "manifest.json")
                .unwrap()
                .unwrap(),
            if committed {
                b"cropped".as_slice()
            } else {
                b"full"
            }
        );
        assert_eq!(fixture.workspace.join(final_report).is_file(), committed);
        assert!(
            pending_workspace(&fixture.records, WORKSPACE)
                .unwrap()
                .is_none()
        );
        assert!(pending(&fixture.marker).unwrap().is_none());
        assert_eq!(fixture.document().raw()["title"], "before");
    }
}

#[test]
fn recovery_preserves_unattempted_edits_even_when_they_match_the_restore_target() {
    let fixture = Fixture::new();
    let mut tx = fixture.child_transaction();
    let current = capture(
        &open_data_directory(&fixture.workspace).unwrap(),
        "same.txt",
        true,
    )
    .unwrap()
    .unwrap();
    tx.change_checked_root(
        &fixture.workspace,
        "new/nested/file.txt",
        None,
        Some(FileState::workspace(b"created".to_vec(), current.mode)),
    )
    .unwrap();
    fixture.plan_change(&mut tx, &fixture.other, b"outside edit");
    tx.interrupt_after(1).unwrap();
    assert!(fixture.workspace.join("new/nested/file.txt").is_file());
    fs::write(fixture.other.join("same.txt"), b"outside edit").unwrap();
    fixture
        .recover(|_, _, _, _| Ok(()), |_, _, _| Ok(false))
        .unwrap();
    assert!(!fixture.workspace.join("new").exists());
    assert_eq!(
        fs::read(fixture.other.join("same.txt")).unwrap(),
        b"outside edit"
    );
}

#[test]
fn committed_recovery_preserves_a_new_edit_matching_the_old_state() {
    let fixture = Fixture::new();
    let mut tx = fixture.child_transaction();
    fixture.plan_change(&mut tx, &fixture.other, b"child restored");
    tx.interrupt_after(1).unwrap();
    fs::write(fixture.other.join("same.txt"), b"before").unwrap();
    let result = fixture.recover(|_, _, _, _| Ok(()), |_, _, _| Ok(true));
    assert_eq!(result.unwrap_err().status, 409);
    assert_eq!(fs::read(fixture.other.join("same.txt")).unwrap(), b"before");
    assert!(pending(&fixture.marker).unwrap().is_some());
}

#[test]
fn child_transaction_holds_actor_path_lock_until_publication_finishes() {
    let fixture = Fixture::new();
    let mut tx = fixture.child_transaction();
    let lock_path = fixture.directory.join("actor-path.lock");
    let path_lock = fs::File::create(&lock_path).unwrap();
    fs2::FileExt::try_lock_exclusive(&path_lock).unwrap();
    tx.hold_path_lock(path_lock);
    fixture.plan_change(&mut tx, &fixture.other, b"child restored");
    let probe = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path)
        .unwrap();
    tx.commit_child(
        &fixture.runtime.store().unwrap(),
        |_| {
            assert!(fs2::FileExt::try_lock_exclusive(&probe).is_err());
            Ok(())
        },
        |_, _| panic!("successful commit doesn't have to recover"),
    )
    .unwrap();
    fs2::FileExt::try_lock_exclusive(&probe).unwrap();
}

#[cfg(unix)]
#[test]
fn mode_changes_and_aliased_parents_are_reported_as_conflicts() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    let (mut tx, next) = fixture.main_transaction();
    let nested = fixture.workspace.join("nested");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("same.txt"), b"before").unwrap();
    let base = open_data_directory(&fixture.workspace).unwrap();
    let current = capture(&base, "nested/same.txt", true).unwrap().unwrap();
    let target = FileState::workspace(b"restored".to_vec(), current.mode);
    tx.change_checked_root(
        &fixture.workspace,
        "nested/same.txt",
        Some(current),
        Some(target),
    )
    .unwrap();
    fixture.plan_change(&mut tx, &fixture.other, b"restored");
    tx.stage().unwrap();

    let path = fixture.other.join("same.txt");
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    fs::set_permissions(&path, fs::Permissions::from_mode(mode ^ 0o100)).unwrap();
    fs::rename(&nested, fixture.workspace.join("old-nested")).unwrap();
    fs::create_dir(&nested).unwrap();
    fs::copy(
        fixture.workspace.join("old-nested/same.txt"),
        nested.join("same.txt"),
    )
    .unwrap();
    let error = tx
        .commit(&fixture.runtime.store().unwrap(), next)
        .unwrap_err();
    assert_eq!(error.error.status, 409);
    let report = error.report.unwrap();
    assert!(
        report.files[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("parent identity")
    );
    assert!(
        report.files[1]
            .reason
            .as_deref()
            .unwrap()
            .contains("permissions")
    );
}

fn init_git(workspace: &Path) {
    Git::new(workspace)
        .read(["init", "--template=", "-b", "initial"])
        .unwrap();
    commit_empty(workspace);
}

fn commit_empty(workspace: &Path) {
    Git::new(workspace)
        .with_config([
            "user.name=Restore Test",
            "user.email=restore@example.invalid",
        ])
        .read(["commit", "--allow-empty", "-m", "same branch"])
        .unwrap();
}

#[test]
fn actor_capture_pins_the_branch_of_a_subdirectory_through_stage_and_restart() {
    let f = Fixture::new();
    init_git(&f.workspace);
    let sub = f.workspace.join("subdirectory");
    fs::create_dir(&sub).unwrap();
    let path = sub.join("nested.txt");
    fs::write(&path, b"before").unwrap();
    let capture = actor::ActorCapture::for_actor(
        &f.runtime.store().unwrap(),
        WORKSPACE,
        CONVERSATION,
        "main",
        "instruction",
    )
    .unwrap()
    .unwrap();
    let pending_edit = capture.begin(&sub, &["nested.txt".into()]).unwrap();
    fs::write(&path, b"after").unwrap();
    commit_empty(&f.workspace);
    pending_edit.finish().unwrap();
    let recorded = actor::actor_dir(&f.marker, "main", false).unwrap().unwrap();
    assert!(
        actor::history(&recorded).unwrap().edits[0]
            .checkout
            .is_some()
    );

    Git::new(&f.workspace)
        .read(["switch", "-c", "different"])
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"after");
    let anchors = HashSet::from(["instruction".into()]);
    let (mut tx, _) = f.main_transaction();
    let bad = actor_restore::stage(
        &f.runtime.store().unwrap(),
        &f.marker,
        &mut tx,
        WORKSPACE,
        CONVERSATION,
        CONVERSATION,
        "main",
        &anchors,
        true,
    )
    .unwrap_err();
    assert_eq!(bad.error.status, 409);
    assert!(
        bad.report.unwrap().files[0]
            .reason
            .as_deref()
            .unwrap()
            .contains("branch changed")
    );
    drop(tx);

    Git::new(&f.workspace).read(["switch", "initial"]).unwrap();
    commit_empty(&f.workspace);
    let (mut tx, _) = f.main_transaction();
    actor_restore::stage(
        &f.runtime.store().unwrap(),
        &f.marker,
        &mut tx,
        WORKSPACE,
        CONVERSATION,
        CONVERSATION,
        "main",
        &anchors,
        true,
    )
    .unwrap();
    tx.interrupt_after(1).unwrap();
    drop(tx);
    assert_eq!(fs::read(&path).unwrap(), b"before");

    Git::new(&f.workspace)
        .read(["switch", "different"])
        .unwrap();
    let error = f
        .recover(
            |_, _, _, _| Ok(()),
            |_, _, _| panic!("main recovery reads the main document"),
        )
        .unwrap_err();
    assert_eq!(error.status, 409);
    assert!(error.message.contains("branch changed"));
    assert_eq!(fs::read(&path).unwrap(), b"before");
    assert!(pending(&f.marker).unwrap().is_some());

    Git::new(&f.workspace).read(["switch", "initial"]).unwrap();
    f.recover(
        |_, _, _, _| Ok(()),
        |_, _, _| panic!("main recovery reads the main document"),
    )
    .unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"after");
    assert!(pending(&f.marker).unwrap().is_none());
}

#[test]
fn actor_settlement_keeps_pending_edit_if_linked_worktree_switches_branches() {
    let f = Fixture::new();
    init_git(&f.workspace);
    let linked = f.directory.join("linked");
    Git::new(&f.workspace)
        .read([
            std::ffi::OsStr::new("worktree"),
            std::ffi::OsStr::new("add"),
            std::ffi::OsStr::new("-b"),
            std::ffi::OsStr::new("linked"),
            linked.as_os_str(),
        ])
        .unwrap();
    let sub = linked.join("subdirectory");
    fs::create_dir(&sub).unwrap();
    let path = sub.join("same.txt");
    fs::write(&path, b"before").unwrap();
    let capture = actor::ActorCapture::for_actor(
        &f.runtime.store().unwrap(),
        WORKSPACE,
        CONVERSATION,
        "main",
        "instruction",
    )
    .unwrap()
    .unwrap();
    let pending = capture.begin(&sub, &["same.txt".into()]).unwrap();
    fs::write(&path, b"after").unwrap();
    Git::new(&linked)
        .read(["switch", "-c", "linked-other"])
        .unwrap();
    assert!(
        pending
            .finish()
            .unwrap_err()
            .to_string()
            .contains("branch changed")
    );
    let recorded = actor::actor_dir(&f.marker, "main", false).unwrap().unwrap();
    let history = actor::history(&recorded).unwrap();
    assert!(history.edits.is_empty());
    assert_eq!(history.pending.len(), 1);
    assert_eq!(fs::read(&path).unwrap(), b"after");
}
