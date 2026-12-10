use std::io::{self, ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::ambient_authority;
use cap_std::fs::{Dir, File, OpenOptions};

use super::MAX_FILE_BYTES;

pub(in crate::tools) const ACCESS_DENIED: &str =
    "路径不在启动工作区内、属于私密路径或包含链接，无法读取。";
const NOT_A_FILE: &str = "不是文件";

// Workspace-local equivalents of the sensitive paths in host_sandbox_policy.py.
const PRIVATE_NAMES: &[&str] = &[
    ".ssh",
    ".aws",
    ".azure",
    ".gcp",
    ".google",
    ".kube",
    ".docker",
    ".gnupg",
    ".npmrc",
    ".netrc",
    ".pypirc",
    ".git-credentials",
    ".bash_history",
    ".zsh_history",
    ".psql_history",
    ".mysql_history",
    ".pgpass",
    "host_api_token",
    "rundata_settings.json",
];

#[derive(Debug, PartialEq, Eq)]
pub(in crate::tools) struct Identity {
    device: u64,
    inode: u64,
}

impl Identity {
    pub(in crate::tools) fn of(metadata: &impl MetadataExt) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        }
    }

    pub(in crate::tools) fn pair(&self) -> [u64; 2] {
        [self.device, self.inode]
    }
}

#[derive(Debug)]
pub(in crate::tools) struct Workspace {
    directory: Dir,
    startup_path: PathBuf,
    canonical_path: PathBuf,
    private_path: Option<PathBuf>,
    private_identity: Identity,
    pub(in crate::tools) data_path: PathBuf,
    attachment: Option<(PathBuf, [u64; 2])>,
}

impl Workspace {
    pub(in crate::tools) fn attachment(path: &Path, data: &Path, identity: Option<[u64; 2]>) -> io::Result<Self> {
        let parent = path.parent().filter(|_| path.is_absolute()).ok_or(ErrorKind::InvalidInput)?;
        let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
        let mut workspace = Self::open(parent, data)?;
        let relative = Path::new(name);
        if contains_private_component(relative) { return Err(ErrorKind::PermissionDenied.into()); }
        let actual = Identity::of(&workspace.open_regular(relative)?.metadata()?).pair();
        if identity.is_some_and(|expected| expected != actual) { return Err(ErrorKind::PermissionDenied.into()); }
        workspace.attachment = Some((relative.to_owned(), actual));
        Ok(workspace)
    }

    pub(in crate::tools) fn attachment_identity(&self) -> Option<[u64; 2]> {
        self.attachment.as_ref().map(|(_, identity)| *identity)
    }
    pub(in crate::tools) fn open_memory_namespace(namespace: String, data_dir: &Path, create: bool, ensure_dir: impl Fn(&Dir, &str) -> io::Result<Dir>) -> io::Result<Self> {
        let data_path = data_dir.to_path_buf();
        let data = open_startup_directory(&data_path)?;
        let private_identity = Identity::of(&data.dir_metadata()?);
        let mut directory = data;
        for name in ["memory", namespace.as_str()] {
            directory = if create {
                ensure_dir(&directory, name)?
            } else {
                directory.open_dir_nofollow(name)?
            };
        }
        let canonical_path = data_path.join("memory").join(namespace);
        Ok(Self { directory, startup_path: canonical_path.clone(), canonical_path, data_path,
            private_path: None, private_identity, attachment: None })
    }

    pub(in crate::tools) fn open_assistant_materials(root: &Path, data_dir: &Path) -> io::Result<Self> {
        let relative=root.strip_prefix(data_dir).map_err(|_|ErrorKind::PermissionDenied)?;
        if !["asta/memory","asta/archives","chat/memory","dream/batches"].iter().any(|allowed|relative==Path::new(allowed)) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut directory=open_startup_directory(data_dir)?;
        let private_identity=Identity::of(&directory.dir_metadata()?);
        for component in relative.components(){
            let Component::Normal(name)=component else{return Err(ErrorKind::PermissionDenied.into());};
            directory=directory.open_dir_nofollow(name)?;
        }
        Ok(Self{directory,startup_path:root.to_owned(),canonical_path:root.to_owned(),private_path:None,
            private_identity,data_path:data_dir.to_owned(),attachment:None})
    }

    pub fn open(workspace: &Path, data_dir: &Path) -> io::Result<Self> {
        let startup_path = std::path::absolute(workspace)?;
        let canonical_path = startup_path.canonicalize()?;
        Self::open_resolved(startup_path, canonical_path, data_dir)
    }

    /// A published root was canonicalized when its owner registered it. Walk that
    /// exact name without following links introduced since publication.
    pub(in crate::tools) fn open_registered(root: &Path, data_dir: &Path) -> io::Result<Self> {
        if !root.is_absolute() {
            return Err(ErrorKind::InvalidInput.into());
        }
        Self::open_resolved(root.to_owned(), root.to_owned(), data_dir)
    }

    fn open_resolved(startup_path: PathBuf, canonical_path: PathBuf, data_dir: &Path) -> io::Result<Self> {
        let data_path = data_dir.canonicalize()?;
        if canonical_path.parent().is_none()
            || canonical_path.starts_with(&data_path)
            || contains_private_component(&canonical_path)
        {
            return Err(io::Error::new(ErrorKind::PermissionDenied, ACCESS_DENIED));
        }
        let directory = open_startup_directory(&canonical_path)?;
        let private_identity = Identity::of(&open_startup_directory(&data_path)?.dir_metadata()?);
        if Identity::of(&directory.dir_metadata()?) == private_identity {
            return Err(io::Error::new(ErrorKind::PermissionDenied, ACCESS_DENIED));
        }
        let private_path = data_path
            .strip_prefix(&canonical_path)
            .ok()
            .map(Path::to_owned);
        Ok(Self {
            directory,
            startup_path,
            canonical_path,
            private_path,
            private_identity,
            data_path,
            attachment: None,
        })
    }

    /// Validate a regular file through this capability before a native user action.
    pub(crate) fn verified_path(&self, raw_path: &str) -> Result<PathBuf, String> {
        let path = self.relative_path(raw_path)?;
        self.open_regular(&path).map_err(open_error)?;
        Ok(self.canonical_path.join(path))
    }

    pub fn read(&self, raw_path: &str) -> Result<(String, Vec<u8>, u64), String> {
        let path = self.relative_path(raw_path)?;
        let file = self.open_regular(&path).map_err(open_error)?;
        let size = file.metadata().map_err(read_error)?.len();
        if size > MAX_FILE_BYTES {
            return Err(too_large(size));
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(read_error)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(too_large(bytes.len() as u64));
        }
        Ok((path.to_string_lossy().into_owned(), bytes, size))
    }

    pub(in crate::tools) fn matches_root(&self, root: &Path) -> bool {
        (root == self.startup_path || root == self.canonical_path)
            && self.directory.dir_metadata().is_ok_and(|saved| {
                open_startup_directory(root).and_then(|dir| dir.dir_metadata())
                    .is_ok_and(|current| Identity::of(&saved) == Identity::of(&current))
            })
    }

    pub(in crate::tools) fn matches_read_result(&self, raw: &str, target: &Path) -> bool {
        // External memory results are absolute. A relative workspace result can
        // have the same suffix without referring to this file.
        if (self.attachment.is_some() || self.canonical_path.starts_with(&self.data_path))
            && !Path::new(raw).is_absolute()
        {
            return false;
        }
        self.relative_path(raw).is_ok_and(|path| path == target)
    }

    pub(in crate::tools) fn relative_path(&self, raw: &str) -> Result<PathBuf, String> {
        let raw = if self.attachment.is_some() { raw } else { raw.trim() };
        let path = Path::new(raw);
        let relative = native_or_workspace_relative(path, raw, &self.startup_path, &self.canonical_path)?;
        let mut path = PathBuf::new();
        for component in relative.components() {
            match component {
                Component::CurDir => {}
                Component::Normal(name) => path.push(name),
                _ => return Err(ACCESS_DENIED.into()),
            }
        }
        if path.as_os_str().is_empty() {
            return Err(NOT_A_FILE.into());
        }
        if self.attachment.as_ref().is_some_and(|(expected, _)| expected != &path)
            || contains_private_component(&path)
            || self
                .private_path
                .as_ref()
                .is_some_and(|private| path.starts_with(private))
        {
            return Err(ACCESS_DENIED.into());
        }
        Ok(path)
    }

    pub(in crate::tools) fn open_regular(&self, path: &Path) -> io::Result<File> {
        let name = path.file_name().ok_or(ErrorKind::IsADirectory)?;
        let parent = self.open_parent(path, false)?;
        let file = parent.open_with(name, &file_options())?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(ErrorKind::IsADirectory.into());
        }
        if metadata.nlink() != 1 || self.attachment_identity().is_some_and(|identity| Identity::of(&metadata).pair() != identity) {
            return Err(ErrorKind::PermissionDenied.into());
        }
        Ok(file)
    }

    pub(in crate::tools) fn open_parent(&self, path: &Path, create: bool) -> io::Result<Dir> {
        let mut parent = None;
        for component in path.parent().expect("validated file path").components() {
            let directory = parent.as_ref().unwrap_or(&self.directory);
            let name = component.as_os_str();
            let child = match directory.open_dir_nofollow(name) {
                Err(error) if create && error.kind() == ErrorKind::NotFound => {
                    match directory.create_dir(name) {
                        Err(error) if error.kind() != ErrorKind::AlreadyExists => {
                            return Err(error);
                        }
                        _ => directory.open_dir_nofollow(name)?,
                    }
                }
                child => child?,
            };
            if Identity::of(&child.dir_metadata()?) == self.private_identity {
                return Err(io::Error::new(ErrorKind::PermissionDenied, ACCESS_DENIED));
            }
            parent = Some(child);
        }
        parent.map_or_else(|| self.directory.try_clone(), Ok)
    }
}

fn native_or_workspace_relative<'a>(
    path: &'a Path, raw: &'a str, startup: &Path, canonical: &Path,
) -> Result<&'a Path, String> {
    // This prefix can genuinely be the registered Host root (e.g.
    // /workspace/project). Only use the virtual prefix when it is not already
    // a native absolute path inside the bound root.
    if let Ok(native) = path.strip_prefix(startup).or_else(|_| path.strip_prefix(canonical)) {
        return Ok(native);
    }
    if raw == "/workspace" {
        return Ok(Path::new(""));
    }
    if let Some(alias) = raw.strip_prefix("/workspace/") {
        return Ok(Path::new(alias));
    }
    if path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))) {
        return Err(ACCESS_DENIED.into());
    }
    Ok(path)
}

#[cfg(test)]
#[path = "../../../../test/2026-11-27_Rust子智能体环境/native_workspace_paths.rs"]
mod native_workspace_tests;

pub(in crate::tools) fn file_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        // A FIFO substituted before the open must fail the regular-file check without blocking.
        options.custom_flags(libc::O_NONBLOCK);
    }
    options
}

fn open_startup_directory(path: &Path) -> io::Result<Dir> {
    let anchor = path.ancestors().last().expect("absolute startup path");
    let mut directory = Dir::open_ambient_dir(anchor, ambient_authority())?;
    let relative = path
        .strip_prefix(anchor)
        .expect("path anchored at filesystem root");
    for component in relative.components() {
        directory = directory.open_dir_nofollow(component.as_os_str())?;
    }
    Ok(directory)
}

pub(super) fn contains_private_component(path: &Path) -> bool {
    let mut previous = String::new();
    for component in path.components() {
        let Component::Normal(name) = component else {
            continue;
        };
        let name = name.to_string_lossy().to_uppercase().to_lowercase();
        if PRIVATE_NAMES.contains(&name.as_str())
            || name.ends_with(".env")
            || name.contains(".env.")
            || (previous == "library" && name == "keychains")
            || (previous == ".astrion" && matches!(name.as_str(), "astrion" | "astrion-desktop"))
            || windows_path_alias(&name)
        {
            return true;
        }
        previous = name;
    }
    false
}

#[cfg(windows)]
fn windows_path_alias(name: &str) -> bool {
    if name.ends_with([' ', '.']) || name.contains(':') {
        return true;
    }
    let stem = name.split('.').next().unwrap_or_default();
    // A short NTFS alias must not bypass the spelling checks for a private file.
    stem.rsplit_once('~').is_some_and(|(_, digits)| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

#[cfg(not(windows))]
fn windows_path_alias(_: &str) -> bool {
    false
}

fn open_error(error: io::Error) -> String {
    match error.kind() {
        ErrorKind::NotFound => "文件不存在".into(),
        ErrorKind::IsADirectory => NOT_A_FILE.into(),
        _ => ACCESS_DENIED.into(),
    }
}

fn read_error(_: io::Error) -> String {
    "读取文件失败".into()
}

fn too_large(size: u64) -> String {
    format!(
        "文件太大 ({:.2}MB > 100.0MB)",
        size as f64 / 1024.0 / 1024.0
    )
}
