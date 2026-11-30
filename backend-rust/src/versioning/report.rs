use std::{
    io,
    path::{Path, PathBuf},
};

use cap_std::fs::Dir;
use serde::Serialize;
use uuid::Uuid;

use super::{FileState, RuntimeError, files, root::RootBinding, validate_path};

#[derive(Debug, Serialize)]
pub struct RestoreFile {
    pub root: PathBuf,
    pub path: String,
    pub status: String,
    pub reason: Option<String>,
}

#[derive(Debug, Default, Serialize)]
pub struct RestoreReport {
    pub report_path: Option<String>,
    pub files: Vec<RestoreFile>,
}

#[derive(Debug)]
pub struct RestoreError {
    pub error: RuntimeError,
    pub report: Option<RestoreReport>,
}

impl From<RuntimeError> for RestoreError {
    fn from(error: RuntimeError) -> Self {
        Self {
            error,
            report: None,
        }
    }
}

impl From<RestoreError> for RuntimeError {
    fn from(failure: RestoreError) -> Self {
        let mut error = failure.error;
        if let Some(path) = failure.report.and_then(|report| report.report_path) {
            error.message = format!("{}. Restore report: {path}", error.message);
        }
        error
    }
}

#[derive(Serialize)]
pub(super) struct RecoveryFile<'a> {
    pub root: &'a Path,
    pub path: &'a str,
    pub before: &'a Option<FileState>,
    pub target: &'a Option<FileState>,
}

#[derive(Serialize)]
struct Manifest<'a> {
    version: u32,
    status: &'a str,
    conversation_id: &'a str,
    files: &'a [RestoreFile],
    #[serde(skip_serializing_if = "slice_empty")]
    recovery: &'a [RecoveryFile<'a>],
}

fn slice_empty<T>(values: &[T]) -> bool {
    values.is_empty()
}

pub(super) fn preflight(
    workspace_root: &Path,
    source_id: &str,
    entries: Vec<RestoreFile>,
) -> io::Result<RestoreReport> {
    let (binding, _) = RootBinding::open(workspace_root, false)?;
    let target = ReportTarget::new(&binding, source_id, Uuid::new_v4())?;
    target.stage("conflict", &entries, &[])?;
    target.publish()?;
    Ok(RestoreReport {
        report_path: Some(target.path()),
        files: entries,
    })
}

pub(super) struct ReportTarget<'a> {
    root: &'a RootBinding,
    source_id: &'a str,
    id: Uuid,
}

impl<'a> ReportTarget<'a> {
    pub fn new(root: &'a RootBinding, source_id: &'a str, id: Uuid) -> io::Result<Self> {
        validate_path(source_id, true)?;
        if source_id.contains('/') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid restore report conversation",
            ));
        }
        Ok(Self {
            root,
            source_id,
            id,
        })
    }

    pub fn path(&self) -> String {
        format!(
            ".astrion/rewind/{}/{}.json",
            self.source_id,
            self.id.simple()
        )
    }

    pub fn stage(
        &self,
        status: &str,
        entries: &[RestoreFile],
        recovery: &[RecoveryFile<'_>],
    ) -> io::Result<()> {
        let folder = self.folder(true)?.expect("restore report folder created");
        let payload = serde_json::to_vec_pretty(&Manifest {
            version: 1,
            status,
            conversation_id: self.source_id,
            files: entries,
            recovery,
        })?;
        if let Some(existing) = files::read(&folder, self.filename())? {
            return if existing == payload {
                Ok(())
            } else {
                Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Restore report was replaced",
                ))
            };
        }
        files::write(&folder, &self.staged_name(), &payload)
    }

    pub fn publish(&self) -> io::Result<()> {
        let folder = self.folder(false)?.ok_or(io::ErrorKind::NotFound)?;
        if files::read(&folder, self.filename())?.is_some() {
            return Ok(());
        }
        folder.rename(self.staged_name(), &folder, self.filename())?;
        files::sync(&folder)
    }

    pub fn discard(&self) -> io::Result<()> {
        if let Some(folder) = self.folder(false)? {
            match folder.remove_file(self.staged_name()) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                result => result?,
            }
            files::sync(&folder)?;
        }
        Ok(())
    }

    fn filename(&self) -> String {
        format!("{}.json", self.id.simple())
    }

    fn staged_name(&self) -> String {
        format!(".{}.pending", self.id.simple())
    }

    fn folder(&self, create: bool) -> io::Result<Option<Dir>> {
        let mut folder = self.root.reopen(false)?;
        for component in [".astrion", "rewind", self.source_id] {
            let Some(child) = files::child(&folder, component, create)? else {
                return Ok(None);
            };
            if create {
                files::sync(&folder)?;
            }
            folder = child;
        }
        Ok(Some(folder))
    }
}
