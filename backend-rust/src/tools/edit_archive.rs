//! Target-owned history of native text edits. Only locally derived directory and file names
//! are used to publish patches. A controller copy is inert data, never an applied patch.
use super::{file_mutation::{FileText, RecordedWrite}, read_file::access::Workspace, shared_edit::editable_path};
use crate::knowledge::storage::{ensure_dir, open_canonical_dir, publish, read_bytes};
use astrion_remote_device::session::Binding;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use cap_fs_ext::DirExt;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt::Write, io::{self, Read}, path::Path, sync::Mutex};

#[path = "../runtime/modify_history/diff.rs"]
mod diff;

static EDIT_HISTORY: Mutex<()> = Mutex::new(());

const STATE_LIMIT: u64 = 16 * 1024 * 1024;
pub(crate) const ARCHIVE_LIMIT: u64 = 24 * 1024 * 1024;
pub(crate) const ARCHIVE_CHUNK: usize = 400 * 1024;

fn archive_dir(root: &Path, scope: &str) -> io::Result<cap_std::fs::Dir> {
    let root = open_canonical_dir(root)?;
    let history = root
        .open_dir_nofollow(".astrion")?
        .open_dir_nofollow("modify_history")?;
    history.open_dir_nofollow(format!("remote-{scope}"))
}

fn checksum(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(digest(&SHA256, bytes))
}

#[derive(Default, Serialize, Deserialize)]
struct Journal(BTreeMap<String, (FileText, FileText)>);

fn text(file: &FileText) -> Option<&str> {
    match file {
        FileText::Missing => Some(""),
        FileText::Text(s) => Some(s),
        FileText::Unavailable { .. } => None,
    }
}

fn lines(file: &FileText) -> usize {
    match file {
        FileText::Unavailable { lines } => *lines,
        _ => text(file).unwrap_or_default().split_inclusive('\n').count(),
    }
}

pub(crate) struct ArchiveKey {
    scope: String,
    task: String,
}

impl ArchiveKey {
    pub(crate) fn new(binding: &Binding, call: &str) -> io::Result<Self> {
        let (task, _) = call
            .split_once('/')
            .filter(|(task, call)| !task.is_empty() && !call.is_empty())
            .ok_or_else(|| io::Error::other("Missing file edit task or call ID"))?;
        let scope = serde_json::to_vec(&(
            &binding.controller,
            &binding.target.device,
            &binding.target.share,
            &binding.activation,
            &binding.id,
        ))?;
        Ok(Self {
            scope: checksum(&scope),
            task: checksum(task.as_bytes()),
        })
    }

    fn publish_patch(&self, root: &Path, bytes: &[u8]) -> io::Result<()> {
        let root = open_canonical_dir(root)?;
        let history = ensure_dir(&ensure_dir(&root, ".astrion")?, "modify_history")?;
        let scope = ensure_dir(&history, &format!("remote-{}", self.scope))?;
        let name = format!("{}.diff", self.task);
        if bytes.is_empty() {
            return match scope.remove_file(&name) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        }
        publish(&scope, &name, bytes, true)
    }

    pub(crate) fn copy_verified(
        &self,
        root: &Path,
        bytes: &[u8],
        expected: &str,
    ) -> io::Result<()> {
        if checksum(bytes) != expected {
            return Err(io::Error::other("编辑档案摘要不符。"));
        }
        self.publish_patch(root, bytes)
    }

    fn load_patch(&self, root: &Path) -> io::Result<Vec<u8>> {
        read_bytes(
            &archive_dir(root, &self.scope)?,
            &format!("{}.diff", self.task),
            ARCHIVE_LIMIT,
        )
    }

    pub(super) fn chunk(&self, root: &Path, offset: u64) -> io::Result<Value> {
        let bytes = self.load_patch(root)?;
        let offset = usize::try_from(offset).map_err(io::Error::other)?;
        let remaining = bytes
            .get(offset..)
            .ok_or_else(|| io::Error::other("修改留痕偏移无效。"))?;
        Ok(
            json!({"success":true,"bytes":STANDARD.encode(&remaining[..remaining.len().min(ARCHIVE_CHUNK)])}),
        )
    }

    pub(crate) fn summarize_local(
        &self,
        root: &Path,
        metadata: &Value,
        size: usize,
    ) -> io::Result<Vec<Value>> {
        let files = metadata
            .as_array()
            .ok_or_else(|| io::Error::other("编辑档案缺少文件清单。"))?;
        if size == 0 && files.is_empty() {
            return Ok(Vec::new());
        }
        let patch = String::from_utf8(self.load_patch(root)?).map_err(io::Error::other)?;
        let mut sections = patch.split("\ndiff --git ").skip(1);
        let mut rows_left = 8000;
        let mut bytes_left = 80000;
        let mut summary = Vec::new();
        for file in files {
            let mut file = file.clone();
            if file["has_patch"] == true {
                let section = sections
                    .next()
                    .ok_or_else(|| io::Error::other("修改留痕缺少文件段。"))?;
                let (rows, truncated) = patch_rows(section, &mut rows_left, &mut bytes_left);
                file["lines"] = json!(rows);
                file["truncated"] = json!(truncated);
            }
            summary.push(file);
        }
        Ok(summary)
    }

    pub(super) fn record(
        &self,
        root: &Path,
        data: &Path,
        binding: &Binding,
        edit: RecordedWrite,
    ) -> io::Result<Value> {
        self.record_many(root, data, binding, [edit])
    }

    fn record_many(&self, root: &Path, data: &Path, binding: &Binding, edits: impl IntoIterator<Item = RecordedWrite>) -> io::Result<Value> {
        let _guard = EDIT_HISTORY.lock().map_err(|_| io::Error::other("目标修改留痕不可用。"))?;
        let storage = ensure_dir(
            &open_canonical_dir(&data.canonicalize()?)?,
            "remote-edit-history",
        )?;
        let scope = ensure_dir(&storage, &self.scope)?;
        let name = format!("{}.json", self.task);
        let mut journal: Journal = match read_bytes(&scope, &name, STATE_LIMIT) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Journal::default(),
            Err(error) => return Err(error),
        };
        for edit in edits {
            let relative = edit
                .path
                .components()
                .map(|part| {
                    part.as_os_str()
                        .to_str()
                        .ok_or_else(|| io::Error::other("编辑路径需要 UTF-8"))
                })
                .collect::<io::Result<Vec<_>>>()?
                .join("/");
            let entry = journal
                .0
                .entry(relative)
                .or_insert((edit.before, FileText::Missing));
            entry.1 = edit.after;
        }
        let state = serde_json::to_vec(&journal)?;
        if state.len() as u64 > STATE_LIMIT {
            return Err(io::Error::other("目标编辑档案超出存储限额。"));
        }
        let mut patch = String::new();
        let mut files = Vec::new();
        for (path, (before, after)) in &journal.0 {
            if before == after && text(before).is_some() {
                continue;
            }
            if patch.is_empty() {
                writeln!(
                    patch,
                    "# Astrion Remote · {} · {}",
                    binding.target.device_name.escape_debug(),
                    binding.target.name.escape_debug()
                )
                .unwrap();
            }
            let new = matches!(before, FileText::Missing);
            let (added, removed, has_patch) = match (text(before), text(after)) {
                (Some(a), Some(b)) => {
                    let changes = diff::Diff::new(a, b);
                    let (added, removed) = changes.counts();
                    let start = patch.len();
                    changes.patch(path, new, &mut patch);
                    (added, removed, patch.len() > start)
                }
                _ => {
                    writeln!(
                        patch,
                        "# {} · 未完整显示 · +{} / -{}",
                        path.escape_debug(),
                        lines(after),
                        lines(before)
                    )
                    .unwrap();
                    (lines(after), lines(before), false)
                }
            };
            files.push(json!({"path":path,"status":if new {"added"} else if matches!(after, FileText::Missing) {"deleted"} else {"modified"},"added":added,"removed":removed,"has_patch":has_patch,"truncated":!has_patch}));
        }
        publish(&scope, &name, &state, true)?;
        self.publish_patch(root, patch.as_bytes())?;
        let sha = checksum(patch.as_bytes());
        Ok(json!({"sha256":sha,"size":patch.len(),"files":files}))
    }
}

pub(crate) fn capture_remote_command(
    root: std::path::PathBuf, data: std::path::PathBuf, binding: Binding, call: String,
) -> crate::process_runtime::Capture {
    Box::new(move |cwd, paths| {
        let workspace = Workspace::open_registered(cwd, &data)?;
        let prefix = cwd.strip_prefix(&root).map_err(io::Error::other)?;
        let mut snapshots = Vec::with_capacity(paths.len());
        for raw in paths {
            let path = workspace.relative_path(raw).map_err(io::Error::other)?;
            if !editable_path(&path) { return Err(io::Error::other("不能归档版本库或 Astrion 内部记录。")); }
            let before = capture_command_file(&workspace, &path)?;
            snapshots.push((path.clone(), prefix.join(path), before));
        }
        let key = ArchiveKey::new(&binding, &call)?;
        Ok(Box::new(move || {
            let changes = snapshots.into_iter().map(|(path, archive_path, before)| {
                let after = capture_command_file(&workspace, &path)?;
                Ok(RecordedWrite { path: archive_path, before, after })
            }).collect::<io::Result<Vec<_>>>()?;
            let mut archive = key.record_many(&root, &data, &binding, changes)?;
            archive["operation_id"] = json!(call);
            Ok(Some(archive))
        }))
    })
}

fn capture_command_file(workspace: &Workspace, path: &Path) -> io::Result<FileText> {
    let file = match workspace.open_regular(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(FileText::Missing),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take((FileText::LIMIT + 1) as u64).read_to_end(&mut bytes)?;
    Ok(FileText::capture(Some(&bytes)))
}

fn patch_rows(section: &str, rows_left: &mut usize, bytes_left: &mut usize) -> (Vec<Value>, bool) {
    let mut rows = Vec::new();
    let mut position = None;
    for line in section.lines() {
        if let Some(header) = line.strip_prefix("@@ -") {
            let start = |range: &str| range.split(',').next()?.parse::<usize>().ok();
            let Some((old, rest)) = header.split_once(" +") else {
                continue;
            };
            let Some((new, _)) = rest.split_once(" @@") else {
                continue;
            };
            position = start(old).zip(start(new));
            if !rows.is_empty() {
                rows.push(json!({"type":"sep"}));
            }
            continue;
        }
        let Some((old, new)) = position.as_mut() else {
            continue;
        };
        let Some((kind, content)) = line.split_at_checked(1) else {
            continue;
        };
        if !matches!(kind, " " | "+" | "-") {
            continue;
        }
        if *rows_left == 0 || *bytes_left < content.len() {
            return (rows, true);
        }
        *rows_left -= 1;
        *bytes_left -= content.len();
        let mut row = json!({"type":match kind { "+" => "add", "-" => "remove", _ => "context" }, "content":content});
        if kind != "+" {
            row["old_no"] = json!(*old);
            *old += 1;
        }
        if kind != "-" {
            row["new_no"] = json!(*new);
            *new += 1;
        }
        rows.push(row);
    }
    (rows, false)
}
