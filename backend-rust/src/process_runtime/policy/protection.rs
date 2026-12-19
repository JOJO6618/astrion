//! Keep implicit, role-specific capabilities separate from ordinary grants.
//! A user grant on a parent must never turn an implicit read into a write.
use super::{HostPolicy, SandboxAccess, denied, expand, path_text, rule};
use crate::process_runtime::data_guard::{DataGuard, MESSAGE};
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

pub(super) struct Grants {
    pub writable: Vec<String>,
    pub readable: Vec<String>,
    pub builtin: BTreeMap<PathBuf, bool>,
}

impl HostPolicy {
    pub(super) fn grants(
        &self,
        workspace: &Path,
        include_memory: bool,
        mut writable: Vec<String>,
        mut readable: Vec<String>,
    ) -> io::Result<Grants> {
        if !self.guard.allowed {
            // Explicit grants, including existing grants, environment and
            // assistant workspace aliases, cannot create an exception.
            let usable = |item: &String| match expand(item) {
                Ok(path) => self.guard.check(&path).is_ok(),
                Err(_) => true, // preserve validation of malformed settings
            };
            writable.retain(usable);
            readable.retain(usable);
        }
        let mut builtin = BTreeMap::new();
        let mut insert = |path: PathBuf, write: bool| -> io::Result<()> {
            let available = if self.guard.allowed {
                path.is_dir()
            } else {
                DataGuard::builtin(&self.data, &path)?
            };
            if available {
                builtin.insert(path, write);
            }
            Ok(())
        };
        if self.isolated {
            // Dream owns precisely its fixed batch, never all batch history.
            if self.guard.contains(workspace) {
                let batches = self.data.join("dream/batches");
                if workspace == batches || !workspace.starts_with(&batches) {
                    return Err(denied(MESSAGE));
                }
                insert(workspace.to_owned(), false)?;
            }
        } else {
            for root in self
                .assistant_workspaces
                .iter()
                .map(PathBuf::as_path)
                .chain(include_memory.then_some(workspace))
            {
                if let Ok(key) = crate::knowledge::workspace_namespace(root) {
                    insert(self.data.join("memory").join(key), true)?;
                }
            }
            for root in &self.assistant_writable {
                insert(root.clone(), true)?;
            }
            for root in &self.assistant_readable {
                insert(root.clone(), false)?;
            }
        }
        for (path, write) in &builtin {
            if *write {
                writable.push(path_text(path)?.to_owned());
            } else {
                readable.push(path_text(path)?.to_owned());
            }
        }
        readable.extend(writable.iter().cloned());
        Ok(Grants {
            writable,
            readable,
            builtin,
        })
    }

    pub(super) fn protect_profile(
        &self,
        profile: &mut String,
        builtin: &BTreeMap<PathBuf, bool>,
        access: SandboxAccess,
        fixed: bool,
    ) -> io::Result<()> {
        if self.guard.allowed {
            return Ok(());
        }
        // Seatbelt uses the last matching rule. This block follows *all*
        // ordinary allows (including attachments) and precedes hard denies.
        let mut parents = std::collections::BTreeSet::new();
        for root in self.guard.roots() {
            rule(profile, "deny file-read* file-write*", "subpath", root)?;
            parents.extend(root.ancestors().skip(1).filter(|p| p.parent().is_some()));
        }
        // A writable ancestor must not be renamed to carry a protected tree
        // outside the path-based deny rules. Leave its other children alone.
        for parent in parents {
            rule(profile, "deny file-write-unlink", "literal", parent)?;
        }
        for (path, writable) in builtin {
            for parent in path
                .ancestors()
                .skip(1)
                .take_while(|p| self.guard.contains(p))
            {
                rule(profile, "allow file-read-metadata", "literal", parent)?;
            }
            rule(profile, "allow file-read*", "subpath", path)?;
            if *writable && access.write && !fixed {
                rule(profile, "allow file-write*", "subpath", path)?;
            }
        }
        Ok(())
    }
}
