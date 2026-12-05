use super::read_file::{ReadFile, access::Workspace};
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HostFileRoot {
    Authorized(PathBuf),
    Attachment { path: PathBuf, identity: [u64; 2] },
    ProjectMemory { workspace: PathBuf },
}

impl HostFileRoot {
    pub(crate) fn open(&self, data: &Path, create: bool) -> io::Result<ReadFile> {
        match self {
            Self::Authorized(root) => ReadFile::open(root, data),
            Self::Attachment { path, identity } => {
                Workspace::attachment(path, data, Some(*identity)).map(ReadFile)
            }
            Self::ProjectMemory { workspace } => Workspace::open_memory_namespace(
                crate::knowledge::workspace_namespace(workspace)?,
                data,
                create,
                crate::knowledge::storage::ensure_dir,
            )
            .map(ReadFile),
        }
    }
}
