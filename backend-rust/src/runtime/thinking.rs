//! Ordered visible response blocks and display-only reasoning summaries.

use super::thinking_auxiliary::{SummaryStream, ThinkingWork};
use super::{
    Runtime, RuntimeError,
    store::{Store, read_json, write_atomically},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

struct Block {
    id: String,
    key: String,
    kind: &'static str,
    order: u64,
    text: String,
    native_summary: bool,
    summaries: Vec<String>,
    ended: bool,
    auxiliary: Option<SummaryStream>,
}

/// One model attempt may alternate thinking and text any number of times.
/// Provider item identity also lets a delayed summary update an earlier block.
pub(crate) struct ThinkingStream<'a> {
    runtime: &'a Runtime,
    task: &'a str,
    response: &'a str,
    file_origin: Option<String>,
    blocks: Vec<Block>,
    selected: Value,
    latest_order: Option<u64>,
    active: Option<usize>,
    keep_summary: bool,
    work: Option<&'a ThinkingWork>,
}

impl<'a> ThinkingStream<'a> {
    pub(crate) fn new(
        runtime: &'a Runtime,
        task: &'a str,
        response: &'a str,
        work: Option<&'a ThinkingWork>,
    ) -> Self {
        Self {
            runtime,
            task,
            response,
            file_origin: runtime.store().ok().and_then(|store| {
                let task = store.tasks.get(task)?;
                let root = task.execution_root.as_deref()?;
                let workspace = store.workspaces.get(&task.workspace_id)?;
                Some(crate::worktree::file_origin::origin(workspace, root))
            }),
            blocks: Vec::new(),
            selected: Value::Null,
            latest_order: None,
            active: None,
            keep_summary: false,
            work,
        }
    }

    pub(crate) fn select(&mut self, descriptor: &Value) {
        if let Some(order) = descriptor["output_index"].as_u64() {
            self.latest_order = Some(
                self.latest_order
                    .map_or(order, |previous| previous.max(order)),
            );
        }
        self.selected = descriptor.clone();
    }
    pub(crate) fn tool_order(&self) -> Value {
        self.selected["output_index"].clone()
    }

    fn ensure(&mut self, kind: &'static str, native_summary: bool) -> Result<usize, String> {
        let key = self.selected["item_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(|id| format!("{kind}:{id}"))
            .or_else(|| {
                self.selected["output_index"]
                    .as_u64()
                    .map(|index| format!("{kind}:{index}"))
            });
        if let Some(key) = &key {
            if let Some(index) = self.blocks.iter().position(|block| &block.key == key) {
                return Ok(index);
            }
        } else if let Some(index) = self.active.filter(|index| self.blocks[*index].kind == kind) {
            return Ok(index);
        }
        let order = self.selected["output_index"]
            .as_u64()
            .unwrap_or(self.blocks.len() as u64);
        let late = self.latest_order.is_some_and(|latest| latest > order);
        if !late {
            self.end()?;
        }
        let index = self.blocks.len();
        let id = format!("{}:block:{index}", self.response);
        let auxiliary = if kind == "thinking" {
            self.work.map(|work| work.start_block(self.response, &id))
        } else {
            None
        };
        self.blocks.push(Block {
            id,
            key: key.unwrap_or_else(|| format!("block:{index}")),
            kind,
            order,
            text: String::new(),
            native_summary,
            summaries: Vec::new(),
            ended: late,
            auxiliary,
        });
        if !late {
            self.active = Some(index);
        }
        let block = &self.blocks[index];
        let mut event = json!({
            "response_message_id":self.response,"block_id":block.id,"block_order":order,
            "thinking_generation":block.id,"streaming":!late,
        });
        if let Some(origin) = &self.file_origin {
            event["file_origin"] = json!(origin);
        }
        if native_summary {
            event["native_summary"] = Value::Bool(true);
        }
        self.runtime.emit(self.task, &format!("{kind}_start"), event)?;
        Ok(index)
    }

    pub(crate) fn push(&mut self, text: &str) -> Result<(), String> {
        self.push_kind("thinking", text, false)
    }
    pub(crate) fn push_native(&mut self, text: &str) -> Result<(), String> {
        self.push_kind("thinking", text, true)
    }
    pub(crate) fn push_text(&mut self, text: &str) -> Result<(), String> {
        self.push_kind("text", text, false)
    }

    fn push_kind(&mut self, kind: &'static str, text: &str, native_summary: bool) -> Result<(), String> {
        if text.is_empty() {
            return Ok(());
        }
        let index = self.ensure(kind, native_summary)?;
        let block = &mut self.blocks[index];
        let paragraph;
        let text = if native_summary && !block.text.is_empty() {
            paragraph = format!("\n\n{text}");
            &paragraph[..]
        } else {
            text
        };
        block.text.push_str(text);
        if let Some(auxiliary) = &block.auxiliary {
            auxiliary.push(text);
        }
        self.runtime.emit(
            self.task,
            &format!("{kind}_chunk"),
            json!({
                "content":text,"response_message_id":self.response,"block_id":block.id,
            }),
        )?;
        // A late provider section belongs to its original, already closed block.
        if block.ended {
            self.runtime.emit(self.task, &format!("{kind}_end"), json!({
                "full_content":block.text,"response_message_id":self.response,"block_id":block.id,"streaming":false,
            }))?;
            if let Some(auxiliary) = &block.auxiliary {
                auxiliary.end();
            }
        }
        Ok(())
    }

    pub(crate) fn native_summary(&mut self, text: &str) {
        let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleaned.is_empty() {
            return;
        }
        let key = self.selected["item_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .map(|id| format!("thinking:{id}"))
            .or_else(|| {
                self.selected["output_index"]
                    .as_u64()
                    .map(|index| format!("thinking:{index}"))
            });
        let index = match key {
            Some(key) => self.blocks.iter().position(|block| block.key == key),
            None => self
                .blocks
                .iter()
                .rposition(|block| block.kind == "thinking"),
        };
        let Some(block) = index.map(|index| &mut self.blocks[index]) else {
            return;
        };
        if block.summaries.last() == Some(&cleaned) {
            return;
        }
        block.summaries.push(cleaned);
        publish_block_summary(
            self.runtime,
            self.task,
            self.response,
            &block.id,
            &block.summaries,
            || true,
        );
    }

    pub(crate) fn end(&mut self) -> Result<(), String> {
        if let Some(index) = self.active.take() {
            let block = &mut self.blocks[index];
            if !block.ended {
                self.runtime.emit(self.task, &format!("{}_end", block.kind), json!({
                    "full_content":block.text,"response_message_id":self.response,"block_id":block.id,
                }))?;
                if let Some(auxiliary) = &block.auxiliary {
                    auxiliary.end();
                }
                block.ended = true;
            }
        }
        Ok(())
    }

    pub(crate) fn attach(&self, message: &mut Value) {
        let mut blocks: Vec<_> = self.blocks.iter().collect();
        blocks.sort_by_key(|block| block.order);
        for (field, kind) in [("content", "text"), ("reasoning_content", "thinking")] {
            if blocks.iter().any(|block| block.kind == kind) {
                message[field] = json!(super::content_blocks::aggregate(
                    blocks.iter().filter(|block| block.kind == kind)
                        .map(|block| (block.text.as_str(), block.native_summary)),
                ));
            }
        }
        message["display_blocks"] = json!(
            blocks
                .into_iter()
                .map(|block| {
                    let mut item = json!({"id":block.id,"type":block.kind,"content":block.text,"order":block.order});
                    if let Some(origin) = &self.file_origin { item["file_origin"] = json!(origin); }
                    item
                })
                .collect::<Vec<_>>()
        );
    }

    #[cfg(test)]
    pub(crate) fn display_blocks(&self) -> Value {
        let mut message = json!({});
        self.attach(&mut message);
        message["display_blocks"].take()
    }

    pub(crate) fn keep(&mut self) {
        self.keep_summary = true;
        for block in &mut self.blocks {
            if let (Some(work), Some(auxiliary)) = (self.work, block.auxiliary.take()) {
                work.keep(auxiliary);
            }
        }
    }
    pub(crate) fn started(&self) -> bool {
        self.blocks.iter().any(|block| block.kind == "thinking")
    }
}

impl Drop for ThinkingStream<'_> {
    fn drop(&mut self) {
        if self.keep_summary {
            return;
        }
        for block in &mut self.blocks {
            let ran_auxiliary = block.auxiliary.is_some();
            if let Some(auxiliary) = block.auxiliary.take() {
                auxiliary.cancel();
            }
            if let Some(work) = self.work {
                work.remove(&block.id);
            }
            if (ran_auxiliary || !block.summaries.is_empty())
                && let Ok(store) = self.runtime.store()
            {
                let _ = update_summary(&store, self.task, self.response, &block.id, None);
            }
        }
    }
}

pub(super) fn publish_block_summary(
    runtime: &Runtime,
    task: &str,
    response: &str,
    generation: &str,
    summaries: &[String],
    active: impl FnOnce() -> bool,
) -> bool {
    let Some(text) = summaries.last() else {
        return false;
    };
    let revision = summaries.len();
    let entry =
        json!({"text":text,"revision":revision,"generation":generation,"summaries":summaries});
    if let Ok(mut store) = runtime.store()
        && active()
        && super::writable_task(&mut store, task).is_ok()
        && update_summary(&store, task, response, generation, Some(entry)).is_ok()
    {
        store.tasks.get_mut(task).expect("locked thinking task").emit("thinking_summary", json!({
            "response_message_id":response,"block_id":generation,"generation":generation,"summary":text,"revision":revision,
        }));
        return true;
    }
    false
}

fn update_summary(
    store: &Store,
    task: &str,
    response: &str,
    generation: &str,
    entry: Option<Value>,
) -> Result<(), RuntimeError> {
    let task = store
        .tasks
        .get(task)
        .ok_or_else(RuntimeError::task_not_found)?;
    let id = &task.conversation_id;
    let directory = if task.workspace_id.is_empty() {
        store.data_dir.join("chat/conversations")
    } else {
        store
            .conversation_path(&task.workspace_id, id)?
            .parent()
            .expect("conversation parent")
            .to_owned()
    };
    let path = summary_path(&directory, id)
        .ok_or_else(|| RuntimeError::bad_request("Invalid conversation ID"))?;
    let parent = path.parent().expect("summary directory");
    if entry.is_some() {
        match fs::create_dir(parent) {
            Ok(()) => (),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(RuntimeError::storage(error)),
        }
    }
    if !fs::symlink_metadata(parent).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(RuntimeError::storage(
            "Thinking summary directory is unavailable",
        ));
    }
    let mut state = read_json(&path)?.unwrap_or_else(|| json!({"version":1,"responses":{}}));
    if state["version"] != 1 {
        return Err(RuntimeError::storage("Invalid thinking summary version"));
    }
    let records = state["responses"]
        .as_object_mut()
        .ok_or_else(|| RuntimeError::storage("Invalid thinking summaries"))?;
    if let Some(entry) = entry {
        let record = records
            .entry(response)
            .or_insert_with(|| json!({"blocks":{}}));
        if !record["blocks"].is_object() {
            record["blocks"] = json!({});
        }
        record["blocks"][generation] = entry.clone();
        // Preserve the legacy latest-entry view for existing records and consumers.
        for key in ["text", "revision", "generation", "summaries"] {
            record[key] = entry[key].clone();
        }
    } else {
        let Some(record) = records.get_mut(response) else {
            return Ok(());
        };
        if let Some(blocks) = record["blocks"].as_object_mut() {
            blocks.shift_remove(generation);
        }
        if record["blocks"]
            .as_object()
            .is_none_or(|blocks| blocks.is_empty())
        {
            records.shift_remove(response);
        }
    }
    write_atomically(&path, &state)
}

fn summary_path(directory: &Path, id: &str) -> Option<PathBuf> {
    let id = id.strip_prefix("conv_")?;
    super::store::valid_component(id).then(|| {
        directory
            .join("thinking_summaries")
            .join(format!("conv_{id}.json"))
    })
}

pub(crate) fn decorate(directory: &Path, id: &str, document: &mut Value) {
    let Some(path) = summary_path(directory, id) else {
        return;
    };
    if !path
        .parent()
        .and_then(|path| fs::symlink_metadata(path).ok())
        .is_some_and(|metadata| metadata.is_dir())
    {
        return;
    }
    let Ok(Some(state)) = read_json(&path) else {
        return;
    };
    let Some(messages) = document["messages"].as_array_mut() else {
        return;
    };
    for message in messages {
        let Some(response) = message["message_id"].as_str() else {
            continue;
        };
        let entry = &state["responses"][response];
        if let Some(blocks) = message["display_blocks"].as_array_mut() {
            for block in blocks
                .iter_mut()
                .filter(|block| block["type"] == "thinking")
            {
                let summary = &entry["blocks"][block["id"].as_str().unwrap_or_default()];
                if summary["text"].is_string() {
                    block["thinking_summary"] = summary.clone();
                }
            }
        } else if entry["text"].is_string() && entry["revision"].is_u64() {
            message["thinking_summary"] = entry.clone();
        }
    }
}

/// Citation filtering may correct text after the stream itself has ended.
pub(crate) fn text_corrections(message: &Value) -> Vec<Value> {
    let Some(citations) = message["metadata"].get("citations") else {
        return Vec::new();
    };
    message["display_blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| block["type"] == "text")
        .map(|block| {
            json!({"response_message_id":message["message_id"],"block_id":block["id"],
            "full_content":block["content"],"citations":citations})
        })
        .collect()
}

/// Keep provider content order while placing tool preparation at its own position.
pub(crate) fn with_tools(
    mut actions: Vec<Value>,
    tools: impl Iterator<Item = Value>,
) -> Vec<Value> {
    for tool in tools {
        let position = if let Some(order) = tool["blockOrder"].as_u64() {
            actions
                .iter()
                .position(|action| action["blockOrder"].as_u64().is_some_and(|n| n > order))
        } else {
            let start = tool["start_idx"].as_u64().unwrap_or(u64::MAX);
            Some(
                actions
                    .iter()
                    .rposition(|action| action["start_idx"].as_u64().is_some_and(|n| n <= start))
                    .map_or(0, |n| n + 1),
            )
        }
        .unwrap_or(actions.len());
        actions.insert(position, tool);
    }
    actions
}

pub(crate) fn display_actions(activity: &Value) -> Vec<Value> {
    let Some(task) = activity["task_id"].as_str() else {
        return Vec::new();
    };
    let sources: Vec<(&str, &Value)> = if let Some(blocks) = activity["content_blocks"].as_array() {
        blocks
            .iter()
            .filter_map(|block| Some((block["type"].as_str()?, block)))
            .collect()
    } else {
        vec![
            ("thinking", &activity["thinking_stream"]),
            ("text", &activity["stream"]),
        ]
    };
    let mut actions: Vec<_> = sources.into_iter().filter_map(|(kind, streamed)| {
        let start = streamed["start_idx"].as_u64()?;
        let id = streamed["block_id"].as_str().map(str::to_owned).unwrap_or_else(|| format!("{task}:{start}:{kind}"));
        let mut action = json!({"id":id,"blockId":id,"type":kind,"content":streamed["content"],"start_idx":start,
            "contentBlockId":streamed["block_id"],"blockOrder":streamed["block_order"],
            "timestamp":streamed["timestamp"],"responseMessageId":streamed["response_message_id"],"streaming":streamed["streaming"]});
        if let Some(origin) = streamed["file_origin"].as_str() { action["fileOrigin"] = json!(origin); }
        if kind == "thinking" {
            action["thinkingGeneration"] = streamed["generation"].as_str().map(Value::from).unwrap_or_else(|| streamed["response_message_id"].clone());
            if let Some(summary) = streamed["summary"].as_object() {
                action["thinkingSummary"] = summary["summary"].clone();
                action["thinkingSummaryRevision"] = summary["revision"].clone();
            }
        }
        Some(action)
    }).collect();
    actions.sort_by_key(|action| {
        action["blockOrder"]
            .as_u64()
            .unwrap_or_else(|| action["start_idx"].as_u64().unwrap_or_default())
    });
    actions
}
