use std::{collections::BTreeMap, io, path::Path};

use cap_std::fs::Dir;
use serde_json::{Value, json};

use super::{
    actor::{self, Edit, Version},
    diff,
};

/// Consecutive snapshots may be combined only if nobody changed this file in between.
/// Otherwise the intervening actor's work would appear in the selected instruction's diff.
type Segment<'a> = (&'a Option<Version>, &'a Option<Version>);

pub(super) fn decorate(
    session: &Dir,
    actor_id: &str,
    rows: &mut [Value],
    detail_workspace: Option<&Path>,
) -> io::Result<()> {
    let detail = detail_workspace.is_some();
    let directory = actor::actor_dir(session, actor_id, false)?;
    let archive = directory
        .as_ref()
        .map(actor::history)
        .transpose()?
        .unwrap_or_default();
    let mut edits = BTreeMap::<&str, Vec<&Edit>>::new();
    for edit in &archive.edits {
        edits.entry(&edit.anchor).or_default().push(edit);
    }
    let mut pending = BTreeMap::<&str, usize>::new();
    for edit in archive.pending.values().flatten() {
        *pending.entry(&edit.anchor).or_default() += 1;
    }
    for row in rows {
        let Some(anchor) = row["actor_anchor"].as_str() else {
            continue;
        };
        let pending_files = pending.get(anchor).copied().unwrap_or_default();
        let mut files = Vec::new();
        let mut insertions = 0;
        let mut deletions = 0;
        let mut groups = BTreeMap::<(&Path, &str), (Option<&Path>, Vec<Segment<'_>>)>::new();
        for edit in edits.get(anchor).into_iter().flatten() {
            let (worktree_root, segments) = groups.entry((&edit.root, &edit.path)).or_default();
            if let Some(workspace) = detail_workspace
                && worktree_root.is_none()
            {
                *worktree_root = edit
                    .checkout
                    .as_ref()
                    .and_then(|checkout| checkout.worktree_root())
                    .filter(|root| !workspace.starts_with(root));
            }
            match segments.last_mut() {
                Some((_, after)) if **after == edit.before => *after = &edit.after,
                _ => segments.push((&edit.before, &edit.after)),
            }
        }
        for ((root, path), (worktree_root, segments)) in groups {
            let segments: Vec<_> = segments.into_iter().filter(|(a, b)| a != b).collect();
            if segments.is_empty() {
                continue;
            }
            let dir = directory.as_ref().expect("archived edits have a directory");
            let status = if segments.first().is_some_and(|(a, _)| a.is_none())
                && segments.last().is_some_and(|(_, b)| b.is_some())
            {
                "added"
            } else if segments.last().is_some_and(|(_, b)| b.is_none()) {
                "deleted"
            } else {
                "modified"
            };
            let mut added = 0;
            let mut removed = 0;
            let mut patch = Vec::new();
            let mut truncated = false;
            for (before, after) in segments {
                let before = actor::load(dir, before)?;
                let after = actor::load(dir, after)?;
                let before = before.as_ref().map_or(&[][..], |s| s.bytes.as_slice());
                let after = after.as_ref().map_or(&[][..], |s| s.bytes.as_slice());
                if before.contains(&0) || after.contains(&0) {
                    continue;
                }
                let (Ok(before), Ok(after)) =
                    (std::str::from_utf8(before), std::str::from_utf8(after))
                else {
                    continue;
                };
                let delta = diff::compare(before, after, detail);
                added += delta.insertions;
                removed += delta.deletions;
                if detail {
                    let available = 600usize.saturating_sub(patch.len());
                    truncated |= delta.truncated() || delta.patch.len() > available;
                    patch.extend(delta.patch.iter().take(available).map(|line| json!(line)));
                }
            }
            insertions += added;
            deletions += removed;
            files.push(json!({
                "path": path, "root": root, "worktree_root": worktree_root, "status": status,
                "insertions": added, "deletions": removed, "patch_lines": patch,
                "patch_truncated": truncated
            }));
        }
        row["pending_files"] = json!(pending_files);
        row["insertions"] = json!(insertions);
        row["deletions"] = json!(deletions);
        row["files_changed"] = json!(files.len());
        row["changed"] = json!(!files.is_empty());
        row["files"] = json!(files);
    }
    Ok(())
}
