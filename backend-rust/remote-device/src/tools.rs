//! The standalone Runner reads with the same capability-scoped file implementation as Host.
#[allow(dead_code, unused_imports)]
#[path = "../../src/tools/read_file.rs"]
pub(crate) mod read_file;

#[path = "../../src/tools/shared_media.rs"]
mod shared_media;

#[path = "../../src/tools/shared_read.rs"]
mod shared_read;
pub(crate) use shared_read::shared_project;

#[path = "../../src/tools/shared_worktree.rs"]
pub(crate) mod shared_worktree;

#[allow(dead_code)]
#[path = "../../src/tools/file_mutation.rs"]
mod file_mutation;

#[path = "../../src/tools/shared_edit.rs"]
mod shared_edit;

#[path = "../../src/tools/edit_archive.rs"]
mod edit_archive;

#[path = "../../src/tools/skill_archive.rs"]
pub(crate) mod skill_archive;
pub(crate) use shared_edit::archive_skill as shared_archive_skill;

#[path = "../../src/tools/shared_process.rs"]
pub(crate) mod shared_process;
