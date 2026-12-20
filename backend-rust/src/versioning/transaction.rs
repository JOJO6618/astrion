//! A durable undo log for changes spanning checkpoint records, workspace files and the Agent document.

use std::{
    io,
    path::{Path, PathBuf},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use cap_std::fs::Dir;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::{RuntimeError, Store, files, open_data_directory, storage};
use crate::legacy::LegacyDocument;

#[path = "report.rs"]
mod report;
#[path = "root.rs"]
mod root;

use report::{RecoveryFile, ReportTarget};
pub(super) use report::{RestoreError, RestoreFile, RestoreReport};
pub(super) use root::{Checkout, capture, validate_path};
use root::{
    Identity, ParentBinding, RootBinding, capture_file, missing_parents, open_parent,
    open_parent_with, remove_empty_dir, write_checked,
};

const JOURNAL: &str = ".versioning-transaction.json";
const PROGRESS: &str = ".versioning-transaction-progress.json";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub(super) struct FileState {
    #[serde(with = "encoded")]
    pub bytes: Vec<u8>,
    pub mode: Option<u32>,
}

impl FileState {
    pub fn data(bytes: Vec<u8>) -> Self {
        Self { bytes, mode: None }
    }
    pub fn workspace(bytes: Vec<u8>, mode: Option<u32>) -> Self {
        Self { bytes, mode }
    }
}

mod encoded {
    use super::*;
    use serde::{Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        STANDARD
            .decode(String::deserialize(deserializer)?)
            .map_err(D::Error::custom)
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq, Serialize)]
pub(super) enum Scope {
    Records,
    Workspace,
}

#[derive(Deserialize, Serialize)]
struct Change {
    scope: Scope,
    path: String,
    #[serde(default)]
    root: Option<usize>,
    #[serde(default)]
    parent: Option<ParentBinding>,
    #[serde(default)]
    checkout: Option<Checkout>,
    before: Option<FileState>,
    after: Option<FileState>,
}

#[derive(Deserialize, Serialize)]
struct CreatedDirectory {
    change: usize,
    path: String,
    identity: Identity,
}

#[derive(Deserialize, Serialize)]
struct Progress {
    transaction_id: Uuid,
    attempted: usize,
    created: Vec<CreatedDirectory>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Journal {
    workspace_id: String,
    source_id: String,
    target_id: String,
    execution_root: Option<PathBuf>,
    before: Option<Vec<u8>>,
    after: Vec<u8>,
    #[serde(default)]
    versioning_only: bool,
    changes: Vec<Change>,
    created_workspace_dirs: Vec<String>,
    #[serde(default)]
    execution_binding: Option<RootBinding>,
    #[serde(default)]
    roots: Vec<RootBinding>,
    #[serde(default)]
    transaction_id: Option<Uuid>,
    #[serde(default)]
    actor_id: Option<String>,
    #[serde(default)]
    report_root: Option<RootBinding>,
}

impl Journal {
    fn new(workspace_id: &str, source_id: &str, target_id: &str) -> Self {
        Self {
            workspace_id: workspace_id.into(),
            source_id: source_id.into(),
            target_id: target_id.into(),
            execution_root: None,
            before: None,
            after: Vec::new(),
            versioning_only: false,
            changes: Vec::new(),
            created_workspace_dirs: Vec::new(),
            execution_binding: None,
            roots: Vec::new(),
            transaction_id: Some(Uuid::new_v4()),
            actor_id: None,
            report_root: None,
        }
    }

    pub fn affects_workspace(&self) -> bool {
        self.execution_root.is_some() || !self.roots.is_empty() || self.report_root.is_some()
    }

    pub fn actor_id(&self) -> Option<&str> {
        self.actor_id.as_deref()
    }

    pub fn legacy_execution_root(&self) -> Option<&Path> {
        self.execution_root.as_deref()
    }

    fn tracks_progress(&self) -> bool {
        self.actor_id.is_some() || !self.roots.is_empty()
    }

    fn token(&self) -> io::Result<Uuid> {
        self.transaction_id.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "Missing versioning transaction ID",
            )
        })
    }

    fn report(&self) -> io::Result<Option<ReportTarget<'_>>> {
        self.report_root
            .as_ref()
            .map(|root| ReportTarget::new(root, &self.source_id, self.token()?))
            .transpose()
    }
}

pub(super) struct Transaction<'a> {
    marker: &'a Dir,
    records: &'a Dir,
    workspace: Option<Dir>,
    roots: Vec<Dir>,
    path_locks: Vec<std::fs::File>,
    journal: Journal,
}

impl<'a> Transaction<'a> {
    pub fn new(
        marker: &'a Dir,
        records: &'a Dir,
        workspace_id: &str,
        source_id: &str,
        execution_root: Option<&Path>,
        previous: Option<&Value>,
        next: &LegacyDocument,
    ) -> Result<Self, RuntimeError> {
        let mut journal = Journal::new(workspace_id, source_id, next.source_id());
        let mut workspace = None;
        if let Some(path) = execution_root {
            let (binding, directory) = RootBinding::open(path, true).map_err(storage)?;
            journal.execution_binding = Some(binding);
            journal.execution_root = Some(path.to_owned());
            workspace = Some(directory);
        }
        journal.before = previous.map(fingerprint).transpose().map_err(storage)?;
        journal.after = fingerprint(next.raw()).map_err(storage)?;
        Ok(Self {
            marker,
            records,
            workspace,
            roots: Vec::new(),
            path_locks: Vec::new(),
            journal,
        })
    }

    pub fn new_child(
        marker: &'a Dir,
        records: &'a Dir,
        workspace_id: &str,
        source_id: &str,
        actor_id: &str,
    ) -> Result<Self, RuntimeError> {
        if actor_id.is_empty() {
            return Err(RuntimeError::bad_request("Missing versioning actor ID"));
        }
        let mut journal = Journal::new(workspace_id, source_id, source_id);
        journal.actor_id = Some(actor_id.into());
        Ok(Self {
            marker,
            records,
            workspace: None,
            roots: Vec::new(),
            path_locks: Vec::new(),
            journal,
        })
    }

    pub fn for_versioning(
        marker: &'a Dir,
        records: &'a Dir,
        workspace_id: &str,
        id: &str,
        before: &Value,
        after: &Value,
    ) -> Result<Self, RuntimeError> {
        let mut journal = Journal::new(workspace_id, id, id);
        journal.before = Some(fingerprint(before).map_err(storage)?);
        journal.after = fingerprint(after).map_err(storage)?;
        journal.versioning_only = true;
        Ok(Self {
            marker,
            records,
            workspace: None,
            roots: Vec::new(),
            path_locks: Vec::new(),
            journal,
        })
    }

    pub fn hold_path_lock(&mut self, file: std::fs::File) {
        self.path_locks.push(file);
    }

    pub fn enable_report(&mut self, workspace_root: &Path) -> io::Result<()> {
        let (root, _) = RootBinding::open(workspace_root, false)?;
        ReportTarget::new(&root, &self.journal.source_id, self.journal.token()?)?;
        self.journal.report_root = Some(root);
        Ok(())
    }

    pub fn change(&mut self, scope: Scope, path: &str, after: Option<FileState>) -> io::Result<()> {
        let mut change = Change {
            scope,
            path: path.into(),
            root: None,
            parent: None,
            checkout: None,
            before: None,
            after,
        };
        let workspace = scope == Scope::Workspace;
        validate_path(path, workspace)?;
        self.check_destination(&change)?;
        let base = self.base(&change)?;
        change.before = capture(base, path, workspace)?;
        if change.before == change.after {
            return Ok(());
        }
        if workspace && change.after.is_some() {
            let missing = missing_parents(base, path)?;
            extend_dirs(&mut self.journal.created_workspace_dirs, missing);
        }
        self.journal.changes.push(change);
        Ok(())
    }

    /// The caller must authorize this canonical historical root and the destination
    /// for both reads and writes before handing the plan to the transaction.
    #[cfg(test)]
    pub fn change_checked_root(
        &mut self,
        root: &Path,
        path: &str,
        expected: Option<FileState>,
        target: Option<FileState>,
    ) -> io::Result<()> {
        let checkout = Checkout::capture(root, path)?;
        self.change_checked_checkout(root, path, expected, target, &checkout)
    }

    pub fn change_checked_checkout(
        &mut self,
        root: &Path,
        path: &str,
        expected: Option<FileState>,
        target: Option<FileState>,
        checkout: &Checkout,
    ) -> io::Result<()> {
        validate_path(path, true)?;
        let index = self
            .journal
            .roots
            .iter()
            .position(|binding| binding.path == root);
        let fresh = if index.is_none() {
            Some(RootBinding::open(root, true)?)
        } else {
            None
        };
        let index = index.unwrap_or(self.roots.len());
        let mut change = Change {
            scope: Scope::Workspace,
            path: path.into(),
            root: Some(index),
            parent: None,
            checkout: Some(checkout.clone()),
            before: expected,
            after: target,
        };
        let base = match &fresh {
            Some((_, directory)) => directory,
            None => self.base(&change)?,
        };
        self.check_workspace_destination(root, path)?;
        checkout.check(root, path)?;
        change.parent = ParentBinding::capture(base, path)?;
        if capture(base, path, true)? != change.before {
            return Err(conflict(
                "File content or permissions changed since the restore was planned",
            ));
        }
        if let Some((binding, directory)) = fresh {
            self.roots.push(directory);
            self.journal.roots.push(binding);
        }
        self.journal.changes.push(change);
        Ok(())
    }

    pub fn put(&mut self, path: &str, bytes: Vec<u8>) -> io::Result<()> {
        self.change(Scope::Records, path, Some(FileState::data(bytes)))
    }

    /// Revalidate the complete staged plan before creating its recovery journal.
    pub fn stage(&self) -> Result<(), RestoreError> {
        let (entries, error) = self.preflight();
        match error {
            Some(error) => Err(self.report_conflict(error, entries)),
            None => Ok(()),
        }
    }

    pub fn commit(
        self,
        store: &Store,
        document: LegacyDocument,
    ) -> Result<RestoreReport, RestoreError> {
        if self.journal.actor_id.is_some()
            || self.journal.versioning_only
            || document.source_id() != self.journal.target_id
            || fingerprint(document.raw()).map_err(storage)? != self.journal.after
        {
            return Err(
                RuntimeError::new(409, "Invalid conversation for versioning commit").into(),
            );
        }
        self.commit_with(
            store,
            |journal| store.persist(&journal.workspace_id, document, journal.before.is_none()),
            &no_child,
        )
    }

    pub fn commit_child(
        self,
        store: &Store,
        publish: impl FnOnce(&str) -> Result<(), RuntimeError>,
        applied: impl Fn(&str, &str) -> Result<bool, RuntimeError>,
    ) -> Result<RestoreReport, RestoreError> {
        if self.journal.actor_id.is_none() {
            return Err(RuntimeError::new(409, "Missing child versioning transaction").into());
        }
        self.commit_with(
            store,
            |journal| publish(&journal.token().map_err(storage)?.simple().to_string()),
            &applied,
        )
    }

    pub fn commit_versioning(self, store: &Store, config: Value) -> Result<(), RuntimeError> {
        self.commit_with(
            store,
            |journal| {
                store.update_agent_metadata(
                    &journal.workspace_id,
                    &journal.target_id,
                    |metadata| {
                        let current = fingerprint(&metadata["versioning"]).map_err(storage)?;
                        if journal.before.as_ref() != Some(&current) {
                            return Err(RuntimeError::new(
                                409,
                                "The conversation version setting changed during checkpointing",
                            ));
                        }
                        metadata["versioning"] = config;
                        Ok(())
                    },
                )?
            },
            &no_child,
        )
        .map(|_| ())
        .map_err(Into::into)
    }

    fn commit_with(
        self,
        store: &Store,
        publish: impl FnOnce(&Journal) -> Result<(), RuntimeError>,
        applied: &impl Fn(&str, &str) -> Result<bool, RuntimeError>,
    ) -> Result<RestoreReport, RestoreError> {
        self.verify_report_root(store)?;
        self.verify_document_before(store)?;
        self.stage()?;
        self.record_intent()?;
        let staged = self.stage_report();
        let report = match staged {
            Ok(report) => report,
            Err(error) => return Err(self.abort(0, storage(error))),
        };
        for (index, change) in self.journal.changes.iter().enumerate() {
            if let Err(error) = self.apply(change, true, Some(index)) {
                let untouched = error.kind() == io::ErrorKind::WouldBlock;
                return Err(self.abort(index + usize::from(!untouched), io_failure(error)));
            }
        }
        match self.matches_after() {
            Ok(true) => (),
            Ok(false) => {
                return Err(self.abort(
                    self.journal.changes.len(),
                    RuntimeError::new(409, "A restore destination changed during commit"),
                ));
            }
            Err(error) => return Err(self.abort(self.journal.changes.len(), io_failure(error))),
        }
        if let Err(error) = self.verify_document_before(store) {
            return Err(self.abort(self.journal.changes.len(), error));
        }
        if let Err(error) = publish(&self.journal) {
            return match self.recover(store, applied) {
                Ok(()) => Err(error.into()),
                Err(recovery) => Err(pending_error(error, recovery)),
            };
        }
        if let Err(recovery) = self.finish(true) {
            return Err(pending_error(
                RuntimeError::new(500, "The restore was committed"),
                recovery,
            ));
        }
        Ok(report)
    }

    fn abort(&self, attempted: usize, error: RuntimeError) -> RestoreError {
        let recovery = self.rollback(attempted).and_then(|()| self.finish(false));
        if let Err(recovery) = recovery {
            return pending_error(error, recovery);
        }
        if error.status == 409 {
            let (entries, _) = self.preflight();
            self.report_conflict(error, entries)
        } else {
            error.into()
        }
    }

    fn record_intent(&self) -> Result<(), RuntimeError> {
        if pending(self.marker)?.is_some() {
            return Err(RuntimeError::new(409, "Versioning recovery is pending"));
        }
        if self.journal.affects_workspace() {
            if pending_workspace(self.records, &self.journal.workspace_id)?.is_some() {
                return Err(RuntimeError::new(
                    409,
                    "Workspace versioning recovery is pending",
                ));
            }
            files::write_json(
                self.records,
                &workspace_marker(&self.journal.workspace_id),
                &self.journal.source_id,
            )
            .map_err(storage)?;
        }
        files::write_json(self.marker, JOURNAL, &self.journal).map_err(storage)
    }

    #[cfg(test)]
    pub fn interrupt_after(&self, steps: usize) -> Result<(), RuntimeError> {
        self.stage()?;
        self.record_intent()?;
        self.stage_report().map_err(storage)?;
        for (index, change) in self.journal.changes.iter().take(steps).enumerate() {
            self.apply(change, true, Some(index)).map_err(io_failure)?;
        }
        Ok(())
    }

    fn recover(
        &self,
        store: &Store,
        applied: &impl Fn(&str, &str) -> Result<bool, RuntimeError>,
    ) -> Result<(), RuntimeError> {
        let committed = if let Some(actor) = self.journal.actor_id() {
            applied(
                actor,
                &self.journal.token().map_err(storage)?.simple().to_string(),
            )?
        } else {
            let current = document_fingerprint(store, &self.journal)?;
            let before = current == self.journal.before;
            let after = current.as_ref() == Some(&self.journal.after);
            if !before && !after {
                return Err(RuntimeError::new(
                    409,
                    "The conversation changed during versioning recovery",
                ));
            }
            // Legacy operations can leave their conversation identical. In that
            // case a partial filesystem operation is rolled back.
            after && (!before || self.matches_after().map_err(io_failure)?)
        };
        if committed {
            if self.journal.tracks_progress() {
                // A published restore already verified every destination. A later edit
                // can match the old state, so even that state is a recovery conflict.
                if !self.matches_after().map_err(io_failure)? {
                    return Err(RuntimeError::new(
                        409,
                        "A committed restore destination changed",
                    ));
                }
            } else {
                self.verify_recovery_states(&self.journal.changes)?;
                for change in &self.journal.changes {
                    self.apply(change, true, None).map_err(io_failure)?;
                }
            }
            self.stage_report().map_err(storage)?;
        } else {
            self.rollback(self.journal.changes.len())?;
        }
        self.finish(committed)
    }

    fn verify_recovery_states(&self, changes: &[Change]) -> Result<(), RuntimeError> {
        for change in changes {
            let current = capture(
                self.base(change).map_err(io_failure)?,
                &change.path,
                change.scope == Scope::Workspace,
            )
            .map_err(io_failure)?;
            if current != change.before && current != change.after {
                return Err(RuntimeError::new(
                    409,
                    "A restore destination changed during recovery",
                ));
            }
        }
        Ok(())
    }

    fn rollback(&self, legacy_count: usize) -> Result<(), RuntimeError> {
        let progress = self
            .journal
            .tracks_progress()
            .then(|| self.progress())
            .transpose()
            .map_err(storage)?;
        let count = progress
            .as_ref()
            .map_or(legacy_count, |progress| progress.attempted);
        let changes = &self.journal.changes[..count];
        self.verify_recovery_states(changes)?;
        for change in changes.iter().rev() {
            self.apply(change, false, None).map_err(io_failure)?;
        }
        if let Some(progress) = progress {
            for created in progress.created.iter().rev() {
                let change = &self.journal.changes[created.change];
                let base = self.base(change).map_err(io_failure)?;
                remove_empty_dir(base, &created.path, Some(created.identity))
                    .map_err(io_failure)?;
            }
        } else if count > 0
            && let Some(base) = &self.workspace
        {
            clear_dirs(base, &self.journal.created_workspace_dirs).map_err(io_failure)?;
        }
        Ok(())
    }

    fn progress(&self) -> io::Result<Progress> {
        let transaction_id = self.journal.token()?;
        let existing: Option<Progress> = files::read_json(self.marker, PROGRESS)?;
        let progress = existing
            .filter(|progress| progress.transaction_id == transaction_id)
            .unwrap_or(Progress {
                transaction_id,
                attempted: 0,
                created: Vec::new(),
            });
        if progress.attempted > self.journal.changes.len()
            || progress.created.iter().any(|created| {
                validate_path(&created.path, true).is_err()
                    || self
                        .journal
                        .changes
                        .get(created.change)
                        .is_none_or(|change| {
                            change.scope != Scope::Workspace
                                || change.path == created.path
                                || !Path::new(&change.path).starts_with(&created.path)
                        })
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid restore progress",
            ));
        }
        Ok(progress)
    }

    fn record_attempt(&self, index: usize) -> io::Result<()> {
        let mut progress = self.progress()?;
        if progress.attempted <= index {
            progress.attempted = index + 1;
            files::write_json(self.marker, PROGRESS, &progress)?;
        }
        Ok(())
    }

    fn cancel_attempt(&self, index: usize) -> io::Result<()> {
        let mut progress = self.progress()?;
        progress.attempted = index;
        files::write_json(self.marker, PROGRESS, &progress)
    }

    fn record_directory(&self, index: usize, path: &str, directory: &Dir) -> io::Result<()> {
        let mut progress = self.progress()?;
        progress.created.push(CreatedDirectory {
            change: index,
            path: path.into(),
            identity: Identity::of(&directory.dir_metadata()?),
        });
        files::write_json(self.marker, PROGRESS, &progress)
    }

    fn matches_after(&self) -> io::Result<bool> {
        for change in &self.journal.changes {
            if capture(
                self.base(change)?,
                &change.path,
                change.scope == Scope::Workspace,
            )? != change.after
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn apply(&self, change: &Change, forward: bool, index: Option<usize>) -> io::Result<()> {
        let base = self.base(change)?;
        let workspace = change.scope == Scope::Workspace;
        validate_path(&change.path, workspace)?;
        let (old, new) = if forward {
            (&change.before, &change.after)
        } else {
            (&change.after, &change.before)
        };
        let parent = open_parent(base, &change.path, false)?;
        let current = match &parent {
            Some((parent, name)) => capture_file(parent, name, workspace)?,
            None => None,
        };
        if &current == new && (index.is_none() || old == new) {
            return Ok(());
        }
        if &current != old {
            return Err(conflict("A restore destination changed during versioning"));
        }
        let (parent, name) = match parent {
            Some(parent) => parent,
            None => open_parent_with(base, &change.path, new.is_some(), |path, directory| {
                if let Some(index) = index
                    && workspace
                    && self.journal.tracks_progress()
                {
                    self.record_directory(index, path, directory)?;
                }
                Ok(())
            })?
            .ok_or_else(|| conflict("Restore destination disappeared"))?,
        };
        let verify_destination = || {
            let base = self.base(change)?;
            let Some((current_parent, _)) = open_parent(base, &change.path, false)? else {
                return Err(conflict("Restore destination directory disappeared"));
            };
            if Identity::of(&parent.dir_metadata()?)
                != Identity::of(&current_parent.dir_metadata()?)
                || &capture_file(&parent, &name, workspace)? != old
            {
                return Err(conflict("A restore destination changed during versioning"));
            }
            Ok(())
        };
        let verify = || {
            verify_destination()?;
            if let Some(index) = index
                && self.journal.tracks_progress()
            {
                self.record_attempt(index)?;
                if let Err(error) = verify_destination() {
                    self.cancel_attempt(index)?;
                    return Err(error);
                }
            }
            Ok(())
        };
        match new {
            Some(file) => write_checked(&parent, &name, file, verify),
            None => {
                verify()?;
                parent.remove_file(&name)?;
                files::sync(&parent)
            }
        }
    }

    fn base(&self, change: &Change) -> io::Result<&Dir> {
        match (change.scope, change.root) {
            (Scope::Records, None) => Ok(self.records),
            (Scope::Workspace, Some(index)) => {
                let root = self
                    .journal
                    .roots
                    .get(index)
                    .zip(self.roots.get(index))
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "Unknown versioning root")
                    })?;
                root.0.check(root.1, true)?;
                if let Some(checkout) = &change.checkout {
                    checkout.check(&root.0.path, &change.path)?;
                }
                if let Some(parent) = &change.parent {
                    parent.check(root.1, &change.path)?;
                }
                Ok(root.1)
            }
            (Scope::Workspace, None) => {
                let base = self
                    .workspace
                    .as_ref()
                    .ok_or_else(|| io::Error::other("No workspace scope for versioning"))?;
                if let Some(binding) = &self.journal.execution_binding {
                    binding.check(base, true)?;
                }
                Ok(base)
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid versioning destination scope",
            )),
        }
    }

    fn destination_root(&self, change: &Change) -> Option<&Path> {
        match (change.scope, change.root) {
            (Scope::Workspace, None) => self.journal.execution_root.as_deref(),
            (Scope::Workspace, Some(index)) => self
                .journal
                .roots
                .get(index)
                .map(|binding| binding.path.as_path()),
            _ => None,
        }
    }

    fn check_destination(&self, change: &Change) -> io::Result<()> {
        if let Some(root) = self.destination_root(change) {
            self.check_workspace_destination(root, &change.path)
        } else if self.journal.changes.iter().any(|other| {
            other.scope == change.scope
                && paths_overlap(Path::new(&other.path), Path::new(&change.path))
        }) {
            Err(conflict("Duplicate or overlapping versioning destination"))
        } else {
            Ok(())
        }
    }

    fn check_workspace_destination(&self, root: &Path, path: &str) -> io::Result<()> {
        let destination = root.join(path);
        if self.journal.changes.iter().any(|change| {
            self.destination_root(change)
                .is_some_and(|bound| paths_overlap(&destination, &bound.join(&change.path)))
        }) {
            return Err(conflict("Duplicate or overlapping restore destination"));
        }
        Ok(())
    }

    fn preflight(&self) -> (Vec<RestoreFile>, Option<RuntimeError>) {
        let mut entries = Vec::new();
        let mut failure = None;
        for change in &self.journal.changes {
            let result = self
                .base(change)
                .and_then(|base| capture(base, &change.path, change.scope == Scope::Workspace))
                .and_then(|current| {
                    if current == change.before {
                        Ok(())
                    } else {
                        Err(conflict("File content or permissions changed"))
                    }
                });
            if let Some(root) = self.destination_root(change) {
                entries.push(file_result(
                    root,
                    &change.path,
                    if result.is_ok() { "ready" } else { "conflict" },
                    result.as_ref().err().map(ToString::to_string),
                ));
            }
            if let Err(error) = result {
                failure.get_or_insert_with(|| {
                    RuntimeError::new(
                        409,
                        format!("Restore preflight failed for {}: {error}", change.path),
                    )
                });
            }
        }
        (entries, failure)
    }

    fn report_conflict(&self, mut error: RuntimeError, files: Vec<RestoreFile>) -> RestoreError {
        let mut report = RestoreReport {
            report_path: None,
            files,
        };
        let persisted = (|| {
            let Some(root) = &self.journal.report_root else {
                return Ok::<_, io::Error>(None);
            };
            let target = ReportTarget::new(root, &self.journal.source_id, Uuid::new_v4())?;
            target.stage("conflict", &report.files, &[])?;
            target.publish()?;
            Ok(Some(target.path()))
        })();
        match persisted {
            Ok(path) => report.report_path = path,
            Err(failure) => {
                error.message = format!(
                    "{}. Could not save restore report: {failure}",
                    error.message
                )
            }
        }
        RestoreError {
            error,
            report: Some(report),
        }
    }

    fn stage_report(&self) -> io::Result<RestoreReport> {
        let mut report = RestoreReport::default();
        let mut recovery = Vec::new();
        for change in self
            .journal
            .changes
            .iter()
            .filter(|change| change.before != change.after)
        {
            if let Some(root) = self.destination_root(change) {
                report
                    .files
                    .push(file_result(root, &change.path, "restored", None));
                recovery.push(RecoveryFile {
                    root,
                    path: &change.path,
                    before: &change.before,
                    target: &change.after,
                });
            }
        }
        if let Some(target) = self.journal.report()? {
            target.stage("restored", &report.files, &recovery)?;
            report.report_path = Some(target.path());
        }
        Ok(report)
    }

    fn verify_document_before(&self, store: &Store) -> Result<(), RuntimeError> {
        if self.journal.actor_id.is_none()
            && document_fingerprint(store, &self.journal)? != self.journal.before
        {
            return Err(RuntimeError::new(
                409,
                "The conversation changed during versioning",
            ));
        }
        Ok(())
    }

    fn verify_report_root(&self, store: &Store) -> Result<(), RuntimeError> {
        if let Some(root) = &self.journal.report_root {
            super::verify_workspace_binding(store, &self.journal.workspace_id, Some(&root.path))?;
            root.reopen(false).map_err(io_failure)?;
        }
        Ok(())
    }

    fn finish(&self, committed: bool) -> Result<(), RuntimeError> {
        if let Some(target) = self.journal.report().map_err(storage)? {
            if committed {
                target.publish().map_err(storage)?;
            } else {
                target.discard().map_err(storage)?;
            }
        }
        self.marker.remove_file(JOURNAL).map_err(storage)?;
        files::sync(self.marker).map_err(storage)?;
        if self.journal.tracks_progress() {
            match self.marker.remove_file(PROGRESS) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => (),
                result => result.map_err(storage)?,
            }
            files::sync(self.marker).map_err(storage)?;
        }
        if self.journal.affects_workspace() {
            clear_workspace(self.records, &self.journal.workspace_id)?;
        }
        Ok(())
    }
}

fn file_result(root: &Path, path: &str, status: &str, reason: Option<String>) -> RestoreFile {
    RestoreFile {
        root: root.to_owned(),
        path: path.into(),
        status: status.into(),
        reason,
    }
}

fn paths_overlap(a: &Path, b: &Path) -> bool {
    #[cfg(any(windows, target_os = "macos"))]
    let (a, b) = (
        PathBuf::from(a.to_string_lossy().to_lowercase()),
        PathBuf::from(b.to_string_lossy().to_lowercase()),
    );
    a.starts_with(&b) || b.starts_with(&a)
}

fn extend_dirs(dirs: &mut Vec<String>, missing: Vec<String>) {
    for path in missing {
        if !dirs.contains(&path) {
            dirs.push(path);
        }
    }
}

fn clear_dirs(base: &Dir, dirs: &[String]) -> io::Result<()> {
    for path in dirs.iter().rev() {
        validate_path(path, true)?;
        remove_empty_dir(base, path, None)?;
    }
    Ok(())
}

fn conflict(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::WouldBlock, message)
}

fn io_failure(error: io::Error) -> RuntimeError {
    if error.kind() == io::ErrorKind::WouldBlock {
        RuntimeError::new(409, error.to_string())
    } else {
        storage(error)
    }
}

fn pending_error(error: RuntimeError, recovery: RuntimeError) -> RestoreError {
    RuntimeError::new(
        500,
        format!("{error}. Versioning recovery remains pending: {recovery}"),
    )
    .into()
}

fn document_fingerprint(store: &Store, journal: &Journal) -> Result<Option<Vec<u8>>, RuntimeError> {
    let value = if journal.versioning_only {
        store
            .header(&journal.workspace_id, &journal.target_id)
            .map(|(header, _)| header["metadata"]["versioning"].clone())
    } else {
        store
            .read(&journal.workspace_id, &journal.target_id)
            .map(LegacyDocument::into_raw)
    };
    match value {
        Ok(value) => Ok(Some(fingerprint(&value).map_err(storage)?)),
        Err(error) if error.status == 404 => Ok(None),
        Err(error) => Err(error),
    }
}

fn workspace_marker(workspace_id: &str) -> String {
    format!(".versioning-workspace-{workspace_id}.json")
}

pub(super) fn pending_workspace(
    records: &Dir,
    workspace_id: &str,
) -> Result<Option<String>, RuntimeError> {
    files::read_json(records, &workspace_marker(workspace_id)).map_err(storage)
}

pub(super) fn clear_workspace(records: &Dir, workspace_id: &str) -> Result<(), RuntimeError> {
    match records.remove_file(workspace_marker(workspace_id)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        result => result.map_err(storage)?,
    }
    files::sync(records).map_err(storage)
}

pub(super) fn pending(marker: &Dir) -> Result<Option<Journal>, RuntimeError> {
    files::read_json(marker, JOURNAL).map_err(storage)
}

pub(super) fn write_preflight_report(
    workspace_root: &Path,
    source_id: &str,
    files: Vec<RestoreFile>,
) -> io::Result<RestoreReport> {
    report::preflight(workspace_root, source_id, files)
}

fn no_child(_: &str, _: &str) -> Result<bool, RuntimeError> {
    Err(RuntimeError::new(
        409,
        "Child versioning recovery requires its archive binding",
    ))
}

pub(super) fn recover(
    store: &Store,
    marker: &Dir,
    records: &Dir,
    workspace_id: &str,
    source_id: &str,
    bound_root: &Path,
    journal: Journal,
) -> Result<(), RuntimeError> {
    let legacy = !journal.tracks_progress();
    recover_authorized(
        store,
        marker,
        records,
        workspace_id,
        source_id,
        bound_root,
        journal,
        |_, _| {
            if legacy {
                Ok(())
            } else {
                Err(RuntimeError::new(
                    409,
                    "Versioning recovery requires execution-root authorization",
                ))
            }
        },
        no_child,
    )
}

pub(super) fn recover_authorized(
    store: &Store,
    marker: &Dir,
    records: &Dir,
    workspace_id: &str,
    source_id: &str,
    bound_root: &Path,
    journal: Journal,
    mut authorize: impl FnMut(&Path, &str) -> Result<(), RuntimeError>,
    applied: impl Fn(&str, &str) -> Result<bool, RuntimeError>,
) -> Result<(), RuntimeError> {
    if workspace_id != journal.workspace_id
        || source_id != journal.source_id
        || journal
            .execution_root
            .as_deref()
            .is_some_and(|root| root != bound_root)
        || journal
            .execution_binding
            .as_ref()
            .is_some_and(|binding| Some(&binding.path) != journal.execution_root.as_ref())
    {
        return Err(RuntimeError::new(
            409,
            "Versioning recovery belongs to a different workspace binding",
        ));
    }
    store.conversation_path(workspace_id, &journal.target_id)?;
    for change in &journal.changes {
        validate_path(&change.path, change.scope == Scope::Workspace).map_err(storage)?;
        if let Some(index) = change.root {
            let root = journal
                .roots
                .get(index)
                .ok_or_else(|| storage(io::Error::other("Unknown versioning root")))?;
            if change.scope != Scope::Workspace || change.checkout.is_none() {
                return Err(storage(io::Error::other(
                    "Invalid versioning destination scope",
                )));
            }
            authorize(&root.path, &change.path)?;
        } else if change.scope == Scope::Workspace {
            let root = journal
                .execution_root
                .as_deref()
                .ok_or_else(|| storage(io::Error::other("Missing legacy execution root")))?;
            authorize(root, &change.path)?;
        }
    }
    // Every root on disk must be referenced by an authorized file entry.
    for (index, _) in journal.roots.iter().enumerate() {
        if !journal
            .changes
            .iter()
            .any(|change| change.root == Some(index))
        {
            return Err(storage(io::Error::other("Unreferenced versioning root")));
        }
    }
    let workspace = match &journal.execution_binding {
        Some(binding) => Some(binding.reopen(true).map_err(io_failure)?),
        None => journal
            .execution_root
            .as_deref()
            .map(open_data_directory)
            .transpose()
            .map_err(storage)?,
    };
    let roots = journal
        .roots
        .iter()
        .map(|root| root.reopen(true))
        .collect::<io::Result<Vec<_>>>()
        .map_err(io_failure)?;
    let transaction = Transaction {
        marker,
        records,
        workspace,
        roots,
        path_locks: Vec::new(),
        journal,
    };
    transaction.verify_report_root(store)?;
    transaction.recover(store, &applied)
}

fn fingerprint(raw: &Value) -> io::Result<Vec<u8>> {
    Ok(digest(&SHA256, &serde_json::to_vec(raw)?).as_ref().to_vec())
}

#[cfg(test)]
#[path = "../../../test/2026-11-26_Rust版本恢复/restore_transaction.rs"]
mod tests;
