//! Native write receipts are independent of the workspace restore ledger.

use std::{
    io::{self, ErrorKind},
    path::Path,
};

use crate::{
    knowledge::storage::{ensure_dir, open_canonical_dir, publish, read_bytes},
    runtime::modify_history::diff::Diff,
    tools::write_file::{FileText, RecordedWrite},
};

use super::{history::is_work_id, normalize_conversation, valid_task_id};

const MAX_ARCHIVE: u64 = 16 * 1024 * 1024;

pub(super) fn record(
    workspace: &Path,
    conversation: &str,
    actor: &str,
    anchor: &str,
    root: &Path,
    relative: &str,
    write: RecordedWrite,
) -> io::Result<()> {
    if normalize_conversation(conversation).as_deref() != Some(conversation)
        || !valid_task_id(actor)
        || !is_work_id(anchor)
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let added = write.before == FileText::Missing;
    let body = |value: FileText| match value {
        FileText::Missing => Some(String::new()),
        FileText::Text(text) => Some(text),
        FileText::Unavailable { .. } => None,
    };
    let mut patch = String::new();
    match (body(write.before), body(write.after)) {
        (Some(before), Some(after)) => {
            Diff::new(&before, &after).patch(relative, added, &mut patch)
        }
        _ => patch.push_str(&format!(
            "# {}：文件内容超出限额或不是 UTF-8 文本。\n",
            relative.escape_debug()
        )),
    }
    if patch.is_empty() {
        return Ok(());
    }
    let archive = open_canonical_dir(workspace)?;
    let archive = ensure_dir(&archive, ".astrion")?;
    let archive = ensure_dir(&archive, "modify_history")?;
    let archive = ensure_dir(&archive, conversation)?;
    let archive = ensure_dir(&archive, "children")?;
    let archive = ensure_dir(&archive, actor)?;
    let filename = format!("{anchor}.diff");
    let old = match read_bytes(&archive, &filename, MAX_ARCHIVE) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let exists = old.is_some();
    let mut contents = old.unwrap_or_else(|| format!(
        "# 子智能体修改记录（Astrion Modify History）\n# 对话 {conversation}\n# 子智能体 {actor}\n# 指令 {anchor}\n"
    ).into_bytes());
    let capture = format!(
        "\n# 执行目录 {}\n{patch}",
        root.display().to_string().escape_debug()
    );
    if (contents.len() + capture.len()) as u64 > MAX_ARCHIVE {
        return Err(io::Error::other("子智能体修改记录超过大小限制。"));
    }
    contents.extend_from_slice(capture.as_bytes());
    publish(&archive, &filename, &contents, exists)
}
