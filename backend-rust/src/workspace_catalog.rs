//! Read and update the Host workspace catalog in the existing Python format.

pub mod manage;

use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

/// The initial workspace and Chat handoff share the same local directory.
pub fn default_workspace_path() -> Option<PathBuf> {
    let home = std::env::home_dir().filter(|path| path.is_absolute())?;
    let desktop = ["Desktop", "OneDrive/Desktop", "OneDrive/桌面"]
        .into_iter()
        .map(|path| home.join(path))
        .find(|path| path.is_dir())
        .unwrap_or(home);
    Some(desktop.join("Astrion").join("Default"))
}

#[derive(Clone, Debug)]
pub struct RegisteredWorkspace {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
}

#[derive(Default)]
pub struct HostCatalog {
    pub workspaces: Vec<RegisteredWorkspace>,
    pub default_workspace_id: Option<String>,
    remote_sources: HashMap<uuid::Uuid, String>,
    remote_shares: HashMap<String, (uuid::Uuid, String, uuid::Uuid)>,
}

impl HostCatalog {
    pub fn load(registry: &Path, resources: &Path) -> io::Result<Option<Self>> {
        let raw: Value = match fs::read(registry) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Self::from_raw(&raw, resources).map(Some)
    }

    fn from_raw(raw: &Value, resources: &Path) -> io::Result<Self> {
        if !raw.is_object() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Expected a workspace catalog object",
            ));
        }
        let mut seen = HashSet::new();
        let mut workspaces = Vec::new();
        let mut remote_sources = HashMap::new();
        let mut remote_shares = HashMap::new();
        if let Some(entries) = raw["workspaces"].as_array() {
            for (index, entry) in entries.iter().enumerate() {
                if let Some(workspace) = manage::normalize_entry(entry, index, resources)?
                    && seen.insert(workspace.id.clone())
                {
                    if let Some(share) = entry["remote_share_id"]
                        .as_str()
                        .and_then(|id| uuid::Uuid::parse_str(id).ok())
                    {
                        remote_sources.insert(share, workspace.label.clone());
                        if let Some(namespace) = entry["remote_enabled_for"].as_str() {
                            let activation = entry["remote_activation"].as_str().and_then(|s| uuid::Uuid::parse_str(s).ok()).unwrap_or(share);
                            // A publication names the directory offered by its owner. Resolving an
                            // alias again during catalog reload must not publish a different directory.
                            let published = entry["remote_published_root"].as_str().or(entry["path"].as_str());
                            if published.is_some_and(|path| Path::new(path) == workspace.path) {
                                remote_shares.insert(workspace.id.clone(), (share, namespace.to_owned(), activation));
                            }
                        }
                    }
                    workspaces.push(workspace);
                }
            }
        }
        let mut catalog = Self {
            workspaces,
            default_workspace_id: None,
            remote_sources,
            remote_shares,
        };
        catalog.default_workspace_id = manage::text(raw, "default_workspace_id")
            .filter(|id| seen.contains(*id))
            .map(str::to_owned)
            .or_else(|| {
                catalog
                    .workspaces
                    .first()
                    .map(|workspace| workspace.id.clone())
            });
        Ok(catalog)
    }

    pub fn remote_source_label(&self, id: &str) -> Option<&str> {
        self.remote_sources.get(&uuid::Uuid::parse_str(id).ok()?).map(String::as_str)
    }

    pub fn remote_share(&self, workspace: &str, namespace: &str) -> Option<uuid::Uuid> {
        self.remote_shares
            .get(workspace)
            .filter(|(_, owner, _)| owner == namespace)
            .map(|(id, _, _)| *id)
    }

    pub(crate) fn remote_activation(&self, workspace: &str, namespace: &str) -> Option<uuid::Uuid> {
        self.remote_shares.get(workspace).filter(|(_,owner,_)| owner == namespace).map(|(_,_,activation)| *activation)
    }

    pub fn for_directory(&self, path: &Path) -> Option<&RegisteredWorkspace> {
        self.workspaces
            .iter()
            .filter(|workspace| path.starts_with(&workspace.path))
            .max_by_key(|workspace| workspace.path.components().count())
    }

    pub fn by_id(&self, id: &str) -> Option<&RegisteredWorkspace> {
        self.workspaces.iter().find(|workspace| workspace.id == id)
    }

    pub fn default_workspace(&self) -> Option<&RegisteredWorkspace> {
        self.by_id(self.default_workspace_id.as_deref()?)
    }
}
