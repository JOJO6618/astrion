//! Immutable Host data boundary. Ordinary path grants remain live. Only the
//! user's decision to lift the additional boundary is sampled at startup.
use super::policy::{denied, read_object};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

pub(crate) const SETTING: &str = "allow_astrion_data_access";
pub(crate) const MESSAGE: &str = "Astrion 数据目录受沙箱保护，路径授权不能解除此限制。";
static STARTUP: OnceLock<Arc<DataGuard>> = OnceLock::new();

#[cfg(test)]
#[path = "../../../test/2026-12-19_实例隔离/paths.rs"]
mod instance_tests;

#[derive(Debug)]
pub(crate) struct DataGuard {
    pub(crate) allowed: bool,
    roots: BTreeSet<PathBuf>,
}

/// Called once by both the interactive and headless entry points. Workers
/// created later (including Dream and remote requests) inherit this snapshot.
pub fn initialize(data: &Path, deploy: &Path, extra: &[&Path]) -> io::Result<()> {
    let guard = DataGuard::load(data, deploy, extra)?;
    STARTUP
        .set(Arc::new(guard))
        .map_err(|_| denied("Host data policy already initialized"))
}

pub(crate) fn current() -> Option<&'static DataGuard> {
    STARTUP.get().map(Arc::as_ref)
}

pub(crate) fn for_host(data: &Path, deploy: &Path) -> io::Result<Arc<DataGuard>> {
    if let Some(guard) = STARTUP.get() {
        return Ok(Arc::clone(guard));
    }
    // Embedders and independent test runtimes do not share a global data root.
    let root = if data.ends_with("host/data") {
        data.parent().and_then(Path::parent).unwrap_or(data)
    } else {
        data
    };
    Ok(Arc::new(DataGuard::load(data, deploy, &[root])?))
}

fn normalized(path: &Path) -> PathBuf {
    let path = crate::project_git::path_for_git(path);
    #[cfg(any(target_os = "macos", windows))]
    return PathBuf::from(path.to_string_lossy().to_lowercase());
    #[cfg(not(any(target_os = "macos", windows)))]
    path.to_path_buf()
}

/// Also handles a not-yet-created target below a symlinked parent.
pub(crate) fn resolved(path: &Path) -> io::Result<PathBuf> {
    for parent in path.ancestors() {
        match parent.canonicalize() {
            Ok(mut canonical) => {
                let tail = path.strip_prefix(parent).expect("ancestor");
                if !tail.as_os_str().is_empty() {
                    canonical.push(tail);
                }
                return Ok(canonical);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Err(denied("Cannot resolve sandbox path"))
}

impl DataGuard {
    fn load(data: &Path, deploy: &Path, extra: &[&Path]) -> io::Result<Self> {
        let allowed = read_object(&deploy.join("host_sandbox_policy.json"))?
            .get(SETTING)
            .and_then(|v| v.as_bool())
            == Some(true);
        let mut guard = Self {
            allowed,
            roots: BTreeSet::new(),
        };
        if allowed {
            return Ok(guard);
        }
        // The entry point supplies only paths belonging to this live instance.
        // Never scan other profiles or import the desktop defaults into Runner.
        for path in [data, deploy].into_iter().chain(extra.iter().copied()) {
            guard.add(path)?;
        }
        Ok(guard)
    }

    fn add(&mut self, path: &Path) -> io::Result<()> {
        let path = std::path::absolute(path)?;
        if path.parent().is_none() {
            return Err(denied("Invalid Host data root"));
        }
        self.roots.insert(path.clone());
        match resolved(&path) {
            Ok(real) => {
                self.roots.insert(real);
            }
            // Home directories of other installations can be inaccessible to
            // this Host. Their literal names remain protected.
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => (),
            Err(e) => return Err(e),
        }
        Ok(())
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = &Path> {
        self.roots.iter().map(PathBuf::as_path)
    }

    pub(crate) fn contains(&self, path: &Path) -> bool {
        if self.allowed {
            return false;
        }
        let path = normalized(path);
        self.roots().any(|root| path.starts_with(normalized(root)))
    }

    pub(crate) fn check(&self, path: &Path) -> io::Result<()> {
        if self.allowed {
            return Ok(());
        }
        if self.contains(path) || self.contains(&resolved(path)?) {
            return Err(denied(MESSAGE));
        }
        Ok(())
    }

    // A recursive operation could copy or move a protected descendant even
    // though its own top-level source is an ordinary directory.
    pub(crate) fn check_tree(&self, path: &Path) -> io::Result<()> {
        if self.allowed {
            return Ok(());
        }
        self.check(path)?;
        let real = normalized(&resolved(path)?);
        let literal = normalized(path);
        if self
            .roots()
            .map(normalized)
            .any(|root| root.starts_with(&real) || root.starts_with(&literal))
        {
            return Err(denied(MESSAGE));
        }
        Ok(())
    }

    // Only a trusted, link-free capability may be re-opened below a denied
    // parent. Existing role and mode checks decide its maximum permissions.
    pub(super) fn builtin(data: &Path, path: &Path) -> io::Result<bool> {
        let relative = path.strip_prefix(data).map_err(|_| denied(MESSAGE))?;
        let mut here = data.to_owned();
        for part in relative.components() {
            let std::path::Component::Normal(name) = part else {
                return Err(denied(MESSAGE));
            };
            here.push(name);
            match fs::symlink_metadata(&here) {
                Ok(meta) if meta.is_dir() && !meta.is_symlink() => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
                _ => return Err(denied(MESSAGE)),
            }
        }
        if relative.as_os_str().is_empty() || here.canonicalize()? != path {
            return Err(denied(MESSAGE));
        }
        Ok(true)
    }
}

// Bind-based sandboxes need to hide a protected subtree whenever an ordinary
// ancestor is mounted. A direct grant inside it has already been removed. Only
// explicit built-in mounts are allowed to reappear over the empty view.
#[cfg(any(target_os = "linux", windows, test))]
impl DataGuard {
    pub(crate) fn masks(
        &self,
        workspace: &Path,
        readable: &[String],
    ) -> io::Result<Vec<(PathBuf, bool)>> {
        let mut parents = vec![normalized(workspace)];
        parents.extend(readable.iter().map(|v| normalized(Path::new(v))));
        #[cfg(target_os = "linux")]
        parents.extend(
            astrion_linux_sandbox::protocol::SYSTEM_DIRECTORIES
                .iter()
                .chain(astrion_linux_sandbox::protocol::SYSTEM_FILES)
                .map(|v| PathBuf::from(*v)),
        );
        let mut masks: Vec<(PathBuf, bool)> = Vec::new();
        for path in self.roots() {
            let key = normalized(path);
            if !parents
                .iter()
                .any(|root| key != *root && key.starts_with(root))
            {
                continue;
            }
            // Keep the outermost overlay, never create children in a real
            // directory. The resolved destination of an alias is a separate root.
            if masks
                .iter()
                .any(|(root, _)| key.starts_with(normalized(root)))
            {
                continue;
            }
            let meta = match fs::symlink_metadata(path) {
                Ok(meta) if !meta.is_symlink() => meta,
                Ok(_) => continue,
                // bwrap would create the mountpoint on the user's real parent.
                // Never create placeholder files, or expose a future target.
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    return Err(denied(
                        "无法隔离尚未创建的 Astrion 路径，请缩小父目录授权范围。",
                    ));
                }
                Err(e) => return Err(e),
            };
            if !meta.is_dir() && !meta.is_file() {
                return Err(denied(MESSAGE));
            }
            masks.push((path.to_owned(), meta.is_dir()));
        }
        Ok(masks)
    }
}
