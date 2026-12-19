//! Read-only Git workspace views shared by Host and standalone Remote.
#[path = "workspace/checkout.rs"]
mod checkout;
#[path = "command.rs"]
pub(crate) mod command;
pub(crate) use command::path_for_git;
#[path = "workspace/patch.rs"]
mod patch;
#[path = "repository_root.rs"]
pub(crate) mod repository_root;

pub(super) use checkout::Checkout;
use patch::DiffOptions;
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path};

pub(super) fn checkout_data(
    checkout: &Checkout,
    workspace_root: &Path,
    enabled: bool,
    binding: &Value,
    diff: bool,
    params: &HashMap<String, String>,
) -> Value {
    let branch = checkout.branch();
    let upstream = checkout.upstream();
    let changes = checkout.changes();
    let (additions, deletions) = changes.totals();
    let mut data = json!({
        "has_git": true, "project_path": checkout.root().to_string_lossy(),
        "branch": branch, "upstream": upstream, "additions": additions, "deletions": deletions,
    });
    if diff {
        let options = DiffOptions::from_query(&params);
        data["project_name"] = json!(name(checkout.root()));
        data["context"] = json!(options.context);
        data["files"] = json!(patch::files(&checkout, &changes, &options));
    } else {
        data["project_name"] = json!(name(&workspace_root));
        data["git_worktree_enabled"] = json!(enabled);
        data["git_worktree"] = binding.clone();
    }
    data
}

/// A shared subdirectory never grants access to the enclosing repository's changes.
pub(crate) fn shared_git(
    share: &Path,
    root: &Path,
    reader: crate::tools::read_file::ReadFile,
    diff: bool,
    params: &HashMap<String, String>,
) -> Value {
    let share = command::path_spelling(share);
    let root = command::path_spelling(root);
    let Some(mut checkout) = repository_root::validated_gitdir(&share, &root)
        .ok()
        .flatten()
        .and_then(|git_dir| Checkout::open(&root, Some(git_dir), true))
    else {
        return json!({"has_git":false,"files":[]});
    };
    checkout.shared_reader = Some(reader);
    let mut result = checkout_data(&checkout, &root, false, &Value::Null, diff, params);
    result.as_object_mut().unwrap().remove("project_path");
    if let Some(files) = result["files"].as_array_mut() {
        let mut bytes = 0usize;
        let mut incomplete = false;
        files.retain(|file| {
            let allowed = ["path", "old_path"]
                .iter()
                .filter_map(|k| file[*k].as_str())
                .filter(|p| !p.is_empty())
                .all(|p| checkout.shared_reader.as_ref().unwrap().git_path_allowed(p));
            let size = serde_json::to_vec(file).map_or(usize::MAX, |v| v.len());
            if allowed && size <= 256_000usize.saturating_sub(bytes) {
                bytes += size;
                true
            } else {
                incomplete = true;
                false
            }
        });
        result["incomplete"] = json!(incomplete);
    }
    result
}

pub(super) fn name(path: &Path) -> std::borrow::Cow<'_, str> {
    path.file_name().unwrap_or_default().to_string_lossy()
}
