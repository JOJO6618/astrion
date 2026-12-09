use std::{collections::{BTreeMap, BTreeSet}, fs, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::knowledge::storage;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub initialized: bool,
    pub initial_lookback_days: u32,
    pub enabled_at: f64,
    pub nightly_time: String,
    pub excluded_sources: BTreeSet<String>,
    pub group_model: String,
    pub summary_model: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { enabled: false, initialized: false, initial_lookback_days: 7, enabled_at: 0.0,
            nightly_time: "03:00".into(), excluded_sources: BTreeSet::new(),
            group_model: String::new(), summary_model: String::new() }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct State {
    pub settings: Settings,
    pub cursors: BTreeMap<String, Cursor>,
    pub completed_days: BTreeSet<String>,
    pub last_night: Option<String>,
    pub active_batch: Option<String>,
    #[serde(default)]
    pub retry_batches: Vec<String>,
    pub error: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Cursor {
    pub hashes: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Input {
    pub source: String,
    pub conversation: String,
    pub title: String,
    pub path: String,
    pub start: usize,
    pub chars: usize,
    pub cursor: Cursor,
    pub days: BTreeSet<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Unit {
    pub id: String,
    pub session: String,
    pub inputs: Vec<usize>,
    pub attempts: u16,
    pub error: Option<String>,
    pub report: Option<String>,
}

impl Unit {
    pub fn new(id: String, inputs: Vec<usize>) -> Self {
        Self { id, session: Uuid::new_v4().to_string(), inputs, attempts: 0, error: None, report: None }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Batch {
    pub id: String,
    pub created_at: f64,
    pub night: String,
    pub inputs: Vec<Input>,
    pub groups: Vec<Unit>,
    pub summary: Unit,
    pub delivered_groups: BTreeSet<String>,
    pub generation: u64,
    pub pending_delivery: Option<String>,
    pub complete: bool,
    #[serde(default)]
    pub source_errors: Vec<String>,
}

pub(super) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

pub(crate) fn save(path: &Path, value: &impl Serialize) -> Result<(), String> {
    save_text(path, &serde_json::to_string_pretty(value).map_err(|e| e.to_string())?)
}

pub(crate) fn save_text(path: &Path, text: &str) -> Result<(), String> {
    let parent = path.parent().ok_or("Missing data directory")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let directory = storage::open_canonical_dir(parent).map_err(|e| e.to_string())?;
    let name = path.file_name().and_then(|s| s.to_str()).ok_or("Invalid file name")?;
    storage::publish(&directory, name, text.as_bytes(), path.exists()).map_err(|e| e.to_string())
}

pub(super) fn hash(value: &Value) -> String {
    ring::digest::digest(&ring::digest::SHA256, value.to_string().as_bytes())
        .as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn pack(inputs: &[Input]) -> Vec<Unit> {
    let mut groups = Vec::new();
    let mut current = Vec::new();
    let mut size = 0;
    for (index, input) in inputs.iter().enumerate() {
        if !current.is_empty() && size + input.chars > 40_000 {
            groups.push(Unit::new(format!("group-{}", groups.len() + 1), std::mem::take(&mut current)));
            size = 0;
        }
        current.push(index);
        size += input.chars;
    }
    if !current.is_empty() {
        groups.push(Unit::new(format!("group-{}", groups.len() + 1), current));
    }
    groups
}
