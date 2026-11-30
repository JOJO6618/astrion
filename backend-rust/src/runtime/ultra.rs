use super::{Runtime, RuntimeError};
use serde_json::{Value, json};

pub(super) const ENABLED: &str = include_str!("../../../prompts/main_agent/dynamic/ultra.txt");
const EXIT: &str = "Ultra 模式已退出。从本条用户消息起，恢复本对话的常规协作规则。";

pub(super) fn selection(payload: &Value) -> Result<Option<bool>, RuntimeError> {
    payload
        .get("ultra_selected")
        .map(|value| {
            value
                .as_bool()
                .ok_or_else(|| RuntimeError::bad_request("ultra_selected must be a boolean"))
        })
        .transpose()
}

pub(super) fn apply(effective: &mut bool, selected: bool) -> Option<Value> {
    if *effective == selected {
        return None;
    }
    *effective = selected;
    Some(
        json!({"role":"user", "content":if selected { ENABLED.trim() } else { EXIT },
        "metadata":{"source":"ultra_mode","message_source":"ultra_mode","visibility":"hidden","starts_work":false}}),
    )
}

pub(super) fn first_input(document: &Value) -> bool {
    document["messages"].as_array().is_some_and(Vec::is_empty)
        && document["metadata"]["frozen_system_prompt"].is_null()
        && !document["metadata"].as_object().is_some_and(|meta| {
            meta.iter().any(|(key, value)| {
                key.starts_with("frozen_") && value.as_str().is_some_and(|text| !text.is_empty())
            })
        })
}

pub(super) fn admit(document: &mut Value, payload: &Value) -> Result<Option<Value>, RuntimeError> {
    let first = first_input(document);
    let metadata = &mut document["metadata"];
    let selected = selection(payload)?.unwrap_or(metadata["ultra_selected"] == true);
    let mut effective = metadata["ultra_effective"] == true;
    if first {
        // A pre-created empty conversation may already have a newer menu write.
        if metadata.get("ultra_selected").is_none() {
            metadata["ultra_selected"] = json!(selected);
        }
        metadata["ultra_effective"] = json!(selected);
        return Ok(None);
    }
    let notice = apply(&mut effective, selected);
    metadata["ultra_effective"] = json!(effective);
    Ok(notice)
}

impl Runtime {
    pub fn select_ultra(
        &self,
        workspace: &str,
        id: &str,
        selected: bool,
    ) -> Result<(), RuntimeError> {
        self.store()?.update_agent_metadata(workspace, id, |meta| {
            meta["ultra_selected"] = json!(selected)
        })
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-01_Ultra模式/ultra_contract.rs"]
mod contract;
