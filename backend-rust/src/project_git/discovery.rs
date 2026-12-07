use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use super::{
    GitResult, Workspace,
    view::repository_root::{is_unchanged_directory, validated_gitdir},
};

pub(super) use super::view::command::git_path;

const TTL: Duration = Duration::from_secs(60);
const SKIP_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
    ".astrion",
    ".codegraph",
    ".cache",
    ".next",
    ".nuxt",
];

pub(super) struct Discovery {
    scanned_at: Instant,
    result: Value,
    repositories: Vec<(String, PathBuf)>,
}

pub(super) struct Repository {
    pub id: String,
    pub path: PathBuf,
    pub git_dir: PathBuf,
}

impl Repository {
    pub(super) fn revalidate(&self, workspace_root: &Path) -> GitResult<()> {
        if validated_gitdir(workspace_root, &self.path)?.as_deref() == Some(self.git_dir.as_path())
        {
            return Ok(());
        }
        Err("仓库路径已变化，请刷新仓库列表。".into())
    }
}

impl Workspace {
    pub(super) fn repositories(&self, refresh: bool) -> GitResult<Value> {
        self.with_discovery(refresh, |cache| cache.result.clone())
    }

    pub(super) fn repository(&self, id: &str) -> GitResult<Repository> {
        let path = self
            .with_discovery(false, |cache| {
                cache
                    .repositories
                    .iter()
                    .find(|(key, _)| key == id)
                    .map(|(_, path)| path.clone())
            })?
            .ok_or("仓库不属于该工作区，请刷新仓库列表。")?;
        let git_dir =
            validated_gitdir(&self.root, &path)?.ok_or("仓库路径已变化，请刷新仓库列表。")?;
        Ok(Repository {
            id: id.to_owned(),
            path,
            git_dir,
        })
    }

    fn with_discovery<T>(
        &self,
        refresh: bool,
        project: impl FnOnce(&Discovery) -> T,
    ) -> GitResult<T> {
        let mut cache = self.discovery.lock().map_err(|_| "无法读取仓库索引。")?;
        if refresh
            || cache
                .as_ref()
                .is_none_or(|value| value.scanned_at.elapsed() >= TTL)
        {
            *cache = Some(self.discover());
        }
        Ok(project(
            cache.as_ref().expect("repository discovery populated"),
        ))
    }

    fn discover(&self) -> Discovery {
        let mut repositories = Vec::new();
        let mut warnings = Vec::new();
        let mut pending = Vec::new();
        if is_unchanged_directory(&self.root) {
            pending.push(self.root.clone());
        } else {
            warnings.push(self.warning("工作区目录不存在或不可访问。"));
        }
        while let Some(path) = pending.pop() {
            if !is_unchanged_directory(&path) {
                continue;
            }
            match validated_gitdir(&self.root, &path) {
                Ok(Some(_)) => repositories.push((
                    short_hash(path.as_os_str().as_encoded_bytes()),
                    path.clone(),
                )),
                Ok(None) => {}
                Err(error) => warnings.push(self.warning(&error.0)),
            }
            match fs::read_dir(&path) {
                Ok(entries) => {
                    for entry in entries {
                        match entry.and_then(|entry| Ok((entry.file_type()?, entry))) {
                            Ok((kind, entry))
                                if kind.is_dir()
                                    && !SKIP_DIRS.iter().any(|name| entry.file_name() == *name) =>
                            {
                                pending.push(entry.path());
                            }
                            Ok(_) => {}
                            Err(error) => warnings.push(self.warning(&error.to_string())),
                        }
                    }
                }
                Err(error) => warnings.push(self.warning(&error.to_string())),
            }
        }
        repositories.sort_by_cached_key(|(_, path)| path.to_string_lossy().to_lowercase());
        let rows: Vec<_> = repositories.iter().map(|(id, path)| {
            let relative = path.strip_prefix(&self.root).expect("scoped repository");
            let relative = if relative.as_os_str().is_empty() { Path::new(".") } else { relative };
            json!({
                "id": id,
                "name": path.file_name().unwrap_or_default().to_string_lossy(),
                "path": path.to_string_lossy(),
                "workspaces": [{"workspace_id": self.id, "label": self.label, "relative_path": relative.to_string_lossy()}],
            })
        }).collect();
        let result = json!({
            "repositories": rows,
            "workspaces": [{"workspace_id": self.id, "label": self.label, "path": self.root.to_string_lossy()}],
            "warnings": warnings,
        });
        Discovery {
            scanned_at: Instant::now(),
            result,
            repositories,
        }
    }

    fn warning(&self, error: &str) -> Value {
        json!({"workspace_id": self.id, "error": error})
    }
}

pub(super) fn short_hash(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let hash = digest(&SHA256, bytes);
    let mut short = String::with_capacity(24);
    for byte in &hash.as_ref()[..12] {
        short.push(HEX[(byte >> 4) as usize] as char);
        short.push(HEX[(byte & 0xf) as usize] as char);
    }
    short
}
