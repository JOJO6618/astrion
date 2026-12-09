//! Keep Asta pages out of the v3 tab enum understood by older desktop releases.
//! The HTTP state still contains every tab; only the disk representation differs.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{NavigationError, model::{Kind, PageType, State, Tab}};

const EXTENSION: &str = "asta_page_tabs";

#[derive(Deserialize, Serialize)]
struct SavedPages {
    version: u8,
    tabs: Vec<SavedTab>,
    active_key: String,
    fallback_active_key: String,
}

#[derive(Deserialize, Serialize)]
struct SavedTab {
    position: usize,
    tab: Tab,
    renderer: Option<String>,
}

pub(super) fn load(raw: &Value) -> Result<(State, bool), NavigationError> {
    let mut raw = raw.clone();
    let extension = raw.as_object_mut().and_then(|map| map.remove(EXTENSION));
    // Rewrite the earlier Asta development format on its first successful read.
    let legacy_asta = raw["tabs"].as_array().is_some_and(|tabs|
        tabs.iter().any(|tab| tab["page_type"] == "asta"));
    if let Some(extension) = extension {
        let saved: SavedPages = serde_json::from_value(extension).map_err(NavigationError::storage)?;
        if saved.version != 1 || saved.tabs.len() > 100 {
            return Err(NavigationError::storage("Invalid Asta desktop tab extension"));
        }
        let restore_active = raw["active_key"] == saved.fallback_active_key;
        let tabs = raw["tabs"].as_array_mut()
            .ok_or_else(|| NavigationError::storage("Invalid desktop navigation tabs"))?;
        let mut renderers = Vec::new();
        let mut previous = None;
        for entry in saved.tabs {
            if entry.tab.kind != Kind::Page || entry.tab.page_type != Some(PageType::Asta)
                || !entry.tab.is_main() || previous.is_some_and(|position| position >= entry.position)
            {
                return Err(NavigationError::storage("Invalid Asta desktop tab extension"));
            }
            previous = Some(entry.position);
            if let Some(renderer) = entry.renderer {
                renderers.push((entry.tab.key.clone(), renderer));
            }
            tabs.insert(entry.position.min(tabs.len()),
                serde_json::to_value(entry.tab).map_err(NavigationError::storage)?);
        }
        for (key, renderer) in renderers {
            let map = raw["renderers"].as_object_mut()
                .ok_or_else(|| NavigationError::storage("Invalid desktop navigation renderers"))?;
            map.insert(key, Value::String(renderer));
        }
        if restore_active && !saved.active_key.is_empty() {
            raw["active_key"] = Value::String(saved.active_key);
        }
    }
    let (state, migrated) = State::load(&raw)?;
    Ok((state, migrated || legacy_asta))
}

pub(super) fn save(state: &State) -> Result<Value, NavigationError> {
    let mut raw = serde_json::to_value(state).map_err(NavigationError::storage)?;
    let mut saved = SavedPages { version: 1, tabs: Vec::new(),
        active_key: String::new(), fallback_active_key: state.active_key.clone() };
    let is_asta = |tab: &&Tab| tab.page_type == Some(PageType::Asta);
    if let Some(active) = state.tabs.iter().filter(is_asta).find(|tab| tab.key == state.active_key) {
        saved.active_key = active.key.clone();
        let normal_main = |tab: &&Tab| tab.is_main() && tab.page_type != Some(PageType::Asta);
        saved.fallback_active_key = state.tabs.iter().filter(normal_main)
            .find(|tab| Some(&tab.key) == active.opener_key.as_ref())
            .or_else(|| state.tabs.iter().find(normal_main))
            .map(|tab| tab.key.clone()).unwrap_or_default();
        raw["active_key"] = Value::String(saved.fallback_active_key.clone());
    }
    for (position, tab) in state.tabs.iter().enumerate().filter(|(_, tab)| is_asta(tab)) {
        saved.tabs.push(SavedTab { position, tab: tab.clone(), renderer: state.renderers.get(&tab.key).cloned() });
        raw["renderers"].as_object_mut().unwrap().remove(&tab.key);
    }
    raw["tabs"].as_array_mut().unwrap().retain(|tab| tab["page_type"] != "asta");
    if !saved.tabs.is_empty() {
        raw[EXTENSION] = serde_json::to_value(saved).map_err(NavigationError::storage)?;
    }
    Ok(raw)
}
