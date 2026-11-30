use std::{
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

use cap_fs_ext::{FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::fs::{Dir, Metadata, OpenOptions};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::super::{files, open_data_directory};
use super::{FileState, conflict};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Identity(u64, u64);

impl Identity {
    pub fn of(metadata: &Metadata) -> Self {
        Self(metadata.dev(), metadata.ino())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
enum GitBinding {
    Directory(Identity),
    File(Vec<u8>),
}

/// A canonical directory and its original on-disk identity. Callers authorize the
/// root before opening it, including the Git registration of historical worktrees.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct RootBinding {
    pub path: PathBuf,
    identity: Identity,
    git: Option<GitBinding>,
}

impl RootBinding {
    pub fn open(path: &Path, track_git: bool) -> io::Result<(Self, Dir)> {
        if !path.is_absolute()
            || path
                .components()
                .any(|part| matches!(part, Component::ParentDir))
            || !is_canonical(path)?
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Restore root is not canonical",
            ));
        }
        let directory = open_data_directory(path)?;
        let binding = Self {
            path: path.to_owned(),
            identity: Identity::of(&directory.dir_metadata()?),
            git: if track_git {
                git_binding(&directory)?
            } else {
                None
            },
        };
        Ok((binding, directory))
    }

    pub fn reopen(&self, track_git: bool) -> io::Result<Dir> {
        let (binding, directory) = Self::open(&self.path, track_git)?;
        if binding.identity != self.identity || binding.git != self.git {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Restore root identity changed",
            ));
        }
        Ok(directory)
    }

    pub fn check(&self, directory: &Dir, track_git: bool) -> io::Result<()> {
        if Identity::of(&directory.dir_metadata()?) != self.identity {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Restore root identity changed",
            ));
        }
        self.reopen(track_git).map(drop)
    }
}

fn is_canonical(path: &Path) -> io::Result<bool> {
    if path.canonicalize()? == path {
        return Ok(true);
    }
    #[cfg(windows)]
    return Ok(crate::project_git::canonicalize(path)? == path);
    #[cfg(not(windows))]
    Ok(false)
}

fn git_binding(root: &Dir) -> io::Result<Option<GitBinding>> {
    let metadata = match root.symlink_metadata(".git") {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if metadata.is_dir() {
        return Ok(Some(GitBinding::Directory(Identity::of(&metadata))));
    }
    if !metadata.is_file() || metadata.len() > 64 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Invalid Git binding for restore root",
        ));
    }
    let bytes = files::read(root, ".git")?.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::WouldBlock,
            "Restore root Git binding changed",
        )
    })?;
    Ok(Some(GitBinding::File(
        digest(&SHA256, &bytes).as_ref().to_vec(),
    )))
}

/// The checkout that owns an individual destination. Record symbolic HEAD as
/// the ref itself, so advancing its commit does not change the checkout identity.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Checkout {
    git: Option<GitCheckout>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct GitCheckout {
    directory: PathBuf,
    directory_identity: Identity,
    admin: PathBuf,
    admin_identity: Identity,
    head: Vec<u8>,
}

impl Checkout {
    pub(in crate::runtime::versioning) fn worktree_root(&self) -> Option<&Path> {
        let git = self.git.as_ref()?;
        // Git places linked checkout metadata in <common-dir>/worktrees/<id>.
        let linked_admin = git.admin.parent()?.file_name()? == "worktrees";
        (linked_admin && !git.admin.starts_with(&git.directory)).then_some(git.directory.as_path())
    }

    pub fn capture(root: &Path, path: &str) -> io::Result<Self> {
        validate_path(path, true)?;
        let mut existing = root.to_owned();
        let mut directory = open_data_directory(root)?;
        if let Some((parents, _)) = path.rsplit_once('/') {
            for part in parents.split('/') {
                let Some(child) = files::child(&directory, part, false)? else {
                    break;
                };
                existing.push(part);
                directory = child;
            }
        }
        for ancestor in existing.ancestors() {
            let base = if ancestor == existing {
                directory.try_clone()?
            } else {
                open_data_directory(ancestor)?
            };
            if let Some(git) = checkout_at(ancestor, &base)? {
                return Ok(Self { git: Some(git) });
            }
        }
        Ok(Self { git: None })
    }

    pub fn check(&self, root: &Path, path: &str) -> io::Result<()> {
        if Self::capture(root, path)? != *self {
            return Err(conflict(
                "Git checkout or branch changed since the edit was captured",
            ));
        }
        Ok(())
    }
}

fn checkout_at(path: &Path, checkout: &Dir) -> io::Result<Option<GitCheckout>> {
    let marker = match checkout.symlink_metadata(".git") {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let (admin, directory) = if marker.is_dir() {
        (
            crate::project_git::canonicalize(&path.join(".git"))?,
            files::child(checkout, ".git", false)?.ok_or_else(invalid_checkout)?,
        )
    } else if marker.is_file() {
        let marker = read_git_file(checkout, ".git")?;
        let pointer = marker
            .strip_prefix(b"gitdir: ")
            .ok_or_else(invalid_checkout)?;
        let admin = crate::project_git::canonicalize(&path.join(git_path(pointer)?))?;
        let directory = open_data_directory(&admin)?;
        // Linked Git worktrees supply a backlink. Ordinary submodule and
        // separate-git-dir pointers omit it.
        match directory.symlink_metadata("gitdir") {
            Ok(_) => {
                let backlink = read_git_file(&directory, "gitdir")?;
                if crate::project_git::canonicalize(&admin.join(git_path(&backlink)?))?
                    != crate::project_git::canonicalize(&path.join(".git"))?
                {
                    return Err(invalid_checkout());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        (admin, directory)
    } else {
        return Err(invalid_checkout());
    };
    let head = read_git_file(&directory, "HEAD")?;
    let valid = if let Some(reference) = head.strip_prefix(b"ref: refs/") {
        !reference.is_empty()
            && reference
                .iter()
                .all(|byte| !byte.is_ascii_control() && !byte.is_ascii_whitespace())
    } else {
        matches!(head.len(), 40 | 64) && head.iter().all(u8::is_ascii_hexdigit)
    };
    if !valid {
        return Err(invalid_checkout());
    }
    Ok(Some(GitCheckout {
        directory: crate::project_git::canonicalize(path)?,
        directory_identity: Identity::of(&checkout.dir_metadata()?),
        admin,
        admin_identity: Identity::of(&directory.dir_metadata()?),
        head: digest(&SHA256, &head).as_ref().to_vec(),
    }))
}

fn invalid_checkout() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid Git checkout metadata")
}

fn git_path(bytes: &[u8]) -> io::Result<&Path> {
    if bytes.is_empty() || bytes.contains(&0) {
        return Err(invalid_checkout());
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(Path::new(std::ffi::OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    Ok(Path::new(
        std::str::from_utf8(bytes).map_err(|_| invalid_checkout())?,
    ))
}

fn read_git_file(dir: &Dir, name: &str) -> io::Result<Vec<u8>> {
    const LIMIT: u64 = 64 * 1024;
    let metadata = dir.symlink_metadata(name)?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > LIMIT {
        return Err(invalid_checkout());
    }
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = dir.open_with(name, &options)?;
    let opened = file.metadata()?;
    if !opened.is_file() || opened.nlink() != 1 || Identity::of(&metadata) != Identity::of(&opened)
    {
        return Err(invalid_checkout());
    }
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid_checkout());
    }
    while bytes
        .last()
        .is_some_and(|byte| matches!(byte, b'\n' | b'\r'))
    {
        bytes.pop();
    }
    Ok(bytes)
}

/// The nearest parent that existed at plan time also has to retain its identity.
/// A later missing directory may be created by a sibling change in the plan.
#[derive(Deserialize, Serialize)]
pub(super) struct ParentBinding {
    path: String,
    identity: Identity,
}

impl ParentBinding {
    pub fn capture(base: &Dir, path: &str) -> io::Result<Option<Self>> {
        let Some((parents, _)) = path.rsplit_once('/') else {
            return Ok(None);
        };
        let mut directory = base.try_clone()?;
        let mut prefix = String::new();
        for part in parents.split('/') {
            let Some(child) = files::child(&directory, part, false)? else {
                break;
            };
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            directory = child;
        }
        if prefix.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            path: prefix,
            identity: Identity::of(&directory.dir_metadata()?),
        }))
    }

    pub fn check(&self, base: &Dir, path: &str) -> io::Result<()> {
        validate_path(&self.path, true)?;
        if self.path == path || !Path::new(path).starts_with(&self.path) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid restore parent binding",
            ));
        }
        let Some((parent, name)) = open_parent(base, &self.path, false)? else {
            return Err(conflict("Restore destination parent changed"));
        };
        let Some(directory) = files::child(&parent, &name, false)? else {
            return Err(conflict("Restore destination parent changed"));
        };
        if Identity::of(&directory.dir_metadata()?) != self.identity {
            return Err(conflict("Restore destination parent identity changed"));
        }
        Ok(())
    }
}

pub fn validate_path(path: &str, workspace: bool) -> io::Result<()> {
    let invalid_part = |part: Component<'_>| match part {
        Component::Normal(part) => {
            let text = part.to_string_lossy();
            #[cfg(windows)]
            if text.ends_with(['.', ' ']) {
                return true;
            }
            workspace
                && (text.eq_ignore_ascii_case(".git") || text.eq_ignore_ascii_case(".astrion"))
        }
        _ => true,
    };
    if path.is_empty()
        || path.contains(['\\', ':', '\0'])
        || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        || Path::new(path).components().any(invalid_part)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid versioning destination",
        ));
    }
    Ok(())
}

pub fn capture(base: &Dir, path: &str, workspace: bool) -> io::Result<Option<FileState>> {
    validate_path(path, workspace)?;
    let Some((parent, name)) = open_parent(base, path, false)? else {
        return Ok(None);
    };
    capture_file(&parent, &name, workspace)
}

pub(super) fn capture_file(
    parent: &Dir,
    name: &str,
    workspace: bool,
) -> io::Result<Option<FileState>> {
    let before = match parent.symlink_metadata(name) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let bytes =
        files::read(parent, name)?.ok_or_else(|| conflict("Restore destination disappeared"))?;
    let after = parent.symlink_metadata(name)?;
    if Identity::of(&before) != Identity::of(&after)
        || !after.is_file()
        || before.len() != after.len()
        || before.modified()? != after.modified()?
    {
        return Err(conflict("Restore destination changed while reading"));
    }
    #[cfg(unix)]
    let mode = if workspace {
        use cap_std::fs::MetadataExt;
        if before.mode() != after.mode() {
            return Err(conflict(
                "Restore destination permissions changed while reading",
            ));
        }
        Some(after.mode() & 0o777)
    } else {
        None
    };
    #[cfg(not(unix))]
    let mode = {
        let _ = workspace;
        None
    };
    Ok(Some(FileState { bytes, mode }))
}

pub(super) fn write_checked(
    parent: &Dir,
    name: &str,
    state: &FileState,
    verify: impl Fn() -> io::Result<()>,
) -> io::Result<()> {
    let temporary = format!(".versioning-{}.tmp", Uuid::new_v4());
    let mut options = OpenOptions::new();
    options
        .write(true)
        .create_new(true)
        .follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = parent.open_with(&temporary, &options)?;
    let result = (|| {
        file.write_all(&state.bytes)?;
        #[cfg(unix)]
        if let Some(mode) = state.mode {
            use cap_std::fs::PermissionsExt;
            file.set_permissions(cap_std::fs::Permissions::from_mode(mode & 0o777))?;
        }
        file.sync_all()?;
        drop(file);
        #[cfg(windows)]
        for delay in [10, 20, 40, 80] {
            verify()?;
            match parent.rename(&temporary, parent, name) {
                Err(error) if matches!(error.raw_os_error(), Some(5 | 32 | 33)) => {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                }
                result => return result,
            }
        }
        verify()?;
        parent.rename(&temporary, parent, name)?;
        files::sync(parent)
    })();
    if result.is_err() {
        let _ = parent.remove_file(&temporary);
    }
    result
}

pub(super) fn open_parent(
    base: &Dir,
    path: &str,
    create: bool,
) -> io::Result<Option<(Dir, String)>> {
    open_parent_with(base, path, create, |_, _| Ok(()))
}

pub(super) fn open_parent_with(
    base: &Dir,
    path: &str,
    create: bool,
    mut created: impl FnMut(&str, &Dir) -> io::Result<()>,
) -> io::Result<Option<(Dir, String)>> {
    let mut parts = path.rsplitn(2, '/');
    let name = parts.next().expect("path has filename").to_owned();
    let mut parent = base.try_clone()?;
    if let Some(path) = parts.next() {
        let mut relative = String::new();
        for component in path.split('/') {
            if !relative.is_empty() {
                relative.push('/');
            }
            relative.push_str(component);
            parent = if let Some(child) = files::child(&parent, component, false)? {
                child
            } else if create {
                let owned = match parent.create_dir(component) {
                    Ok(()) => true,
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
                    Err(error) => return Err(error),
                };
                let child = files::child(&parent, component, false)?
                    .ok_or_else(|| conflict("Restore destination directory disappeared"))?;
                if owned {
                    files::sync(&parent)?;
                    created(&relative, &child)?;
                }
                child
            } else {
                return Ok(None);
            };
        }
    }
    Ok(Some((parent, name)))
}

pub(super) fn missing_parents(base: &Dir, path: &str) -> io::Result<Vec<String>> {
    let mut missing = Vec::new();
    let Some((parent, _)) = path.rsplit_once('/') else {
        return Ok(missing);
    };
    let mut directory = Some(base.try_clone()?);
    let mut relative = String::new();
    for part in parent.split('/') {
        if !relative.is_empty() {
            relative.push('/');
        }
        relative.push_str(part);
        if let Some(base) = directory.take() {
            directory = files::child(&base, part, false)?;
        }
        if directory.is_none() {
            missing.push(relative.clone());
        }
    }
    Ok(missing)
}

pub(super) fn remove_empty_dir(
    base: &Dir,
    path: &str,
    identity: Option<Identity>,
) -> io::Result<()> {
    if let Some((parent, name)) = open_parent(base, path, false)? {
        if let Some(identity) = identity {
            match parent.symlink_metadata(&name) {
                Ok(metadata) if metadata.is_dir() && Identity::of(&metadata) == identity => (),
                Ok(_) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        match parent.remove_dir(&name) {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
                ) =>
            {
                ()
            }
            result => result?,
        }
        files::sync(&parent)?;
    }
    Ok(())
}
