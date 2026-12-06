//! Common UTF-8 write and edit operations on an already-authorized workspace file.

#[path = "write_file/edit.rs"]
pub(super) mod edit;
#[path = "write_file/transaction.rs"]
pub(super) mod transaction;

use super::read_file::{access::Workspace, normalize_newlines};
use serde_json::{Map, Value, json};
use std::{borrow::Cow, path::Path};
use transaction::Destination;

pub const WRITE_NAME: &str = "write_file";
pub const EDIT_NAME: &str = "edit_file";

/// Successful workspace mutations return an internal receipt for lossless text history.
pub(crate) struct RecordedWrite {
    pub path: std::path::PathBuf,
    pub before: FileText,
    pub after: FileText,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub(crate) enum FileText {
    Missing,
    Text(String),
    Unavailable { lines: usize },
}

impl FileText {
    pub(crate) const LIMIT: usize = 400_000;

    pub(super) fn capture(bytes: Option<&[u8]>) -> Self {
        let Some(bytes) = bytes else {
            return Self::Missing;
        };
        if bytes.len() <= Self::LIMIT
            && !bytes.contains(&0)
            && let Ok(s) = std::str::from_utf8(bytes)
        {
            return Self::Text(s.into());
        }
        Self::Unavailable {
            lines: bytes.iter().filter(|&&b| b == b'\n').count()
                + usize::from(bytes.last().is_some_and(|&b| b != b'\n')),
        }
    }
}

pub(super) enum Operation<'a> {
    Write { content: &'a str, append: bool },
    Edit(&'a [Value]),
}

impl<'a> Operation<'a> {
    pub(super) fn parse(tool: &str, args: &'a Map<String, Value>) -> Result<Self, String> {
        match tool {
            WRITE_NAME => {
                let content = args
                    .get("content")
                    .map_or(Some(""), Value::as_str)
                    .ok_or("content 必须是字符串")?;
                let append = args
                    .get("append")
                    .map_or(Some(false), Value::as_bool)
                    .ok_or("append 必须是 true 或 false")?;
                Ok(Self::Write { content, append })
            }
            EDIT_NAME => {
                let replacements = args
                    .get("replacements")
                    .and_then(Value::as_array)
                    .filter(|items| !items.is_empty())
                    .ok_or("replacements 必须是非空数组")?;
                if replacements.len() > edit::MAX_GROUPS {
                    return Err("replacements 数量过多，最多支持 100 组".into());
                }
                Ok(Self::Edit(replacements))
            }
            _ => Err("未知的文件修改工具。".into()),
        }
    }
    pub(super) fn commit(
        self,
        workspace: &Workspace,
        path: &Path,
        destination: Destination<'_>,
        before: Option<Vec<u8>>,
        receipt: Option<&mut Option<RecordedWrite>>,
        observe: impl FnOnce(&[u8]),
    ) -> Result<Value, String> {
        let path_display = path.to_string_lossy();
        match self {
            Operation::Write { content, append } => {
                let mode = if append { "a" } else { "w" };
                let encoded = native_bytes(content);
                let output = if append && let Some(previous) = &before {
                    let mut bytes = Vec::new();
                    bytes
                        .try_reserve_exact(previous.len().saturating_add(encoded.len()))
                        .map_err(|_| transaction::TOO_LARGE)?;
                    bytes.extend_from_slice(previous);
                    bytes.extend_from_slice(&encoded);
                    Cow::Owned(bytes)
                } else {
                    encoded
                };
                let identity = destination.commit(workspace, path, &output)?;
                observe(&output);
                if let Some(receipt) = receipt {
                    *receipt = Some(RecordedWrite {
                        path: path.to_owned(),
                        before: FileText::capture(before.as_deref()),
                        after: FileText::capture(Some(&output)),
                    });
                }
                let file_size = output.len();
                let after = decoded(output.into_owned()).unwrap_or_else(|| content.to_owned());
                let mut result = write_result(
                    &path_display,
                    content,
                    mode,
                    before.and_then(decoded),
                    after,
                    file_size,
                );
                if workspace.attachment_identity().is_some() {
                    result["attachment_identity"] = json!(identity);
                }
                Ok(result)
            }
            Operation::Edit(replacements) => {
                let before = before.ok_or("文件不存在")?;
                let original_bytes = receipt.is_some().then(|| FileText::capture(Some(&before)));
                let original = decoded(before).ok_or("文件不是 UTF-8 文本，无法直接读取。")?;
                let edited = match edit::apply(&path_display, &original, replacements) {
                    Ok(edited) => edited,
                    Err(result) => return Ok(result),
                };
                let bytes = native_bytes(&edited.content);
                let identity = destination.commit(workspace, path, &bytes)?;
                observe(&bytes);
                if let Some((receipt, original_bytes)) = receipt.zip(original_bytes) {
                    *receipt = Some(RecordedWrite {
                        path: path.to_owned(),
                        before: original_bytes,
                        after: FileText::capture(Some(&bytes)),
                    });
                }
                let file_size = bytes.len();
                let after = decoded(bytes.into_owned()).expect("UTF-8 text written by edit_file");
                let mut result =
                    write_result(&path_display, &edited.content, "w", Some(original), after, file_size);
                if workspace.attachment_identity().is_some() {
                    result["attachment_identity"] = json!(identity);
                }
                result
                    .as_object_mut()
                    .expect("write result object")
                    .extend(edited.fields);
                Ok(result)
            }
        }
    }
}

fn write_result(
    path: &str,
    written: &str,
    mode: &str,
    before: Option<String>,
    after: String,
    file_size: usize,
) -> Value {
    json!({"success": true, "path": path, "size": written.chars().count(), "file_size": file_size,
        "mode": mode, "original_file": before, "new_file": after})
}

fn decoded(mut bytes: Vec<u8>) -> Option<String> {
    normalize_newlines(&mut bytes);
    String::from_utf8(bytes).ok()
}

fn native_bytes(content: &str) -> Cow<'_, [u8]> {
    if cfg!(windows) {
        Cow::Owned(content.replace('\n', "\r\n").into_bytes())
    } else {
        Cow::Borrowed(content.as_bytes())
    }
}
