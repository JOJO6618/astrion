//! Display references keep the checkout that produced them. A reference is a
//! locator, never a grant. Only the currently bound external root is eligible.
use super::Worktree;
use crate::project_git::{canonicalize, path_for_git};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::path::{Component, Path, PathBuf};

const PREFIX: &str = "@worktree/";
pub(crate) const MAIN: &str = "@worktree/main";

pub(crate) fn origin(workspace: &Path, root: &Path) -> String {
    let workspace = path_for_git(workspace);
    let root = path_for_git(root);
    if root == workspace {
        return MAIN.to_owned();
    }
    let (kind, path) = match root.strip_prefix(workspace.as_ref()) {
        Ok(relative) => ('r', relative),
        Err(_) => ('x', root.as_ref()),
    };
    let name = path.to_string_lossy();
    let name = if cfg!(windows) {
        name.replace('\\', "/")
    } else {
        name.into_owned()
    };
    format!("{PREFIX}{kind}{}", URL_SAFE_NO_PAD.encode(name))
}

pub(crate) fn pinned(path: &str) -> bool {
    path.starts_with(PREFIX)
}

pub(crate) fn reference(workspace: &Path, root: &Path, path: &str) -> String {
    let base = origin(workspace, root);
    if base == MAIN && !pinned(path) {
        path.to_owned()
    } else {
        format!("{base}/{path}")
    }
}

#[derive(Debug)]
pub(crate) struct Target {
    pub root: PathBuf,
    pub file: PathBuf,
}

fn relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// Workspace-relative roots survive workspace relocation. Absolute roots must
/// match the external execution root validated from the live conversation.
pub(crate) fn resolve(workspace: &Path, execution: Option<&Path>, path: &str) -> Option<Target> {
    let workspace = canonicalize(workspace).ok()?;
    let (key, tail) = path.strip_prefix(PREFIX)?.split_once('/')?;
    if !relative(Path::new(tail)) {
        return None;
    }
    let root = if key == "main" {
        workspace.to_owned()
    } else {
        let (kind, encoded) = key.split_at_checked(1)?;
        let stored = PathBuf::from(String::from_utf8(URL_SAFE_NO_PAD.decode(encoded).ok()?).ok()?);
        let directory = match kind {
            "r" if relative(&stored) => workspace.join(stored),
            "x" if stored.is_absolute() && execution == Some(stored.as_path()) => stored,
            _ => return None,
        };
        if canonicalize(&directory).ok()? != directory {
            return None;
        }
        Worktree::new(&workspace)
            .ok()?
            .inspect(&directory)
            .ok()?
            .directory
    };
    Some(Target {
        file: root.join(tail),
        root,
    })
}

#[cfg(test)]
#[path = "../../../test/2026-12-14_文件工作树归属/file_origin.rs"]
mod tests;
