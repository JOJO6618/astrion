//! User-initiated Asta resets span the conversation, timeline and schedule stores.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::{Path, PathBuf}, time::{Duration, Instant}};

use super::{Asta, State, state};
use crate::legacy::LegacyDocument;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ResetKind {
    Context,
    Full,
}

#[derive(Deserialize, Serialize)]
struct Reset {
    kind: ResetKind,
    id: String,
    at: f64,
    workspace: String,
    conversation: String,
}

impl Asta {
    fn reset_path(&self) -> PathBuf {
        self.0.root.join("pending-reset.json")
    }

    pub(super) fn reset_pending(&self) -> bool {
        self.reset_path().is_file()
    }

    pub(super) fn require_no_reset(&self) -> Result<(), String> {
        if self.reset_pending() { return Err("Asta is being reset".into()); }
        Ok(())
    }

    pub(super) fn reset(&self, kind: ResetKind, expected: &str) -> Result<Value, String> {
        let _reset = self.0.reset.lock().map_err(|e| e.to_string())?;
        if self.reset_pending() {
            let pending: Reset = state::load(&self.reset_path())?;
            if pending.kind != kind || pending.conversation != expected {
                return Err("Another Asta reset is already in progress".into());
            }
            return self.finish_reset(&pending);
        }
        let reset = {
            let _dispatch = self.0.dispatch.lock().map_err(|e| e.to_string())?;
            let _cards = self.0.card_writes.lock().map_err(|e| e.to_string())?;
            let _inbound = self.0.inbound.lock().map_err(|e| e.to_string())?;
            let saved = self.state()?;
            if saved.conversation_id != expected { return Err("Asta has already changed; reload and try again".into()); }
            let reset = Reset { kind, id: uuid::Uuid::new_v4().simple().to_string(), at: super::super::now(),
                workspace: saved.workspace_id.clone(), conversation: saved.conversation_id.clone() };
            state::save(&self.reset_path(), &reset)?;
            self.set_manual_requested(false);
            reset
        };
        self.finish_reset(&reset)
    }

    pub(super) fn resume_reset(&self) -> Result<(), String> {
        let Ok(_reset) = self.0.reset.try_lock() else { return Ok(()); };
        if self.reset_pending() {
            self.finish_reset(&state::load(&self.reset_path())?)?;
        }
        Ok(())
    }

    fn finish_reset(&self, reset: &Reset) -> Result<Value, String> {
        let saved = self.state()?.clone();
        let full = reset.kind == ResetKind::Full;
        let cancel = self.0.maintenance_cancel.lock().map_err(|e| e.to_string())?.clone();
        cancel.cancel();
        if saved.conversation_id == reset.conversation {
            if full { self.stop_owned()?; }
            if let Some(id) = self.active_task(&saved)? {
                self.0.runtime.cancel_task(&reset.workspace, &id).map_err(|e| e.message)?;
            }
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        while saved.conversation_id == reset.conversation && self.active_task(&saved)?.is_some() {
            if Instant::now() >= deadline { return Err("Asta is still stopping; reset will resume when it stops".into()); }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _maintenance = self.0.maintenance.blocking_lock();
        let _tools = self.0.tool_execution.lock().map_err(|e| e.to_string())?;
        let _dispatch = self.0.dispatch.lock().map_err(|e| e.to_string())?;
        if full {
            self.schedule_service()?.pause_asta_plans().map_err(|e| e.to_string())?;
        }
        self.reset_model_conversation(reset)?;
        remove_directory(&self.0.root.join("compaction"))?;
        self.clear_old_inbox(reset.at)?;
        let next = if full {
            self.0.timeline.reset()?;
            for directory in ["memory", "archives", "dispatch", "plans"] {
                remove_directory(&self.0.root.join(directory))?;
            }
            for directory in ["memory", "archives"] {
                fs::create_dir_all(self.0.root.join(directory)).map_err(|e| e.to_string())?;
            }
            remove_file(&self.0.root.join("knowledge-reads.json"))?;
            // Versioning snapshots may contain the old model conversation.
            remove_directory(&self.0.catalog.host_data_dir().join("save").join(&reset.conversation))?;
            State { conversation_id: format!("conv_asta_{}", reset.id), created_at: reset.at,
                last_activity: reset.at, full_reset_at: reset.at, default_root: saved.default_root,
                settings: super::Settings { name: saved.settings.name, ..super::Settings::default() }, ..State::default() }
        } else {
            self.interrupt_context_schedules(reset.at)?;
            self.0.timeline.mark_context_reset(&format!("context-reset-{}", reset.id), reset.at)?;
            State { context_reset_at: reset.at, last_activity: reset.at, error: None, ..saved }
        };
        {
            let mut state = self.state()?;
            self.persist(&next)?;
            *state = next;
        }
        *self.0.maintenance_cancel.lock().map_err(|e| e.to_string())? = tokio_util::sync::CancellationToken::new();
        remove_file(&self.reset_path())?;
        self.0.wake.notify_one();
        self.snapshot()
    }

    fn reset_model_conversation(&self, reset: &Reset) -> Result<(), String> {
        let mut store = self.0.runtime.store().map_err(|e| e.message)?;
        if !store.has_conversation(&reset.workspace, &reset.conversation).map_err(|e| e.message)? { return Ok(()); }
        if reset.kind == ResetKind::Full {
            store.delete_conversation(&reset.workspace, &reset.conversation).map_err(|e| e.message)?;
            super::Runtime::close_process_scope(&mut store, &reset.workspace, Some(&reset.conversation));
            super::Runtime::release_mcp_scope(&mut store, &reset.workspace, Some(&reset.conversation));
        } else {
            // Read only the header. Broken message bodies must never block this operation.
            let (mut document, _) = store.header(&reset.workspace, &reset.conversation).map_err(|e| e.message)?;
            document["messages"] = json!([]);
            document["token_statistics"]["current_context_tokens"] = json!(0);
            if let Some(metadata) = document["metadata"].as_object_mut() {
                for key in [super::super::guidance::QUEUE, "asta_active_task", "asta_compaction_id", "asta_request_estimate"] {
                    metadata.remove(key);
                }
                metadata.remove(super::personalization::BASELINE);
                if let Some(frozen) = metadata.get(super::personalization::FROZEN).cloned() {
                    metadata.insert(super::personalization::BASELINE.into(), frozen);
                }
                metadata.insert("context_baseline_pending".into(), json!(true));
            }
            let document = LegacyDocument::from_value(document).map_err(|e| e.message)?;
            store.persist(&reset.workspace, document, false).map_err(|e| e.message)?;
        }
        store.cleared_through.remove(&(reset.workspace.clone(), reset.conversation.clone()));
        Ok(())
    }

    fn clear_old_inbox(&self, through: f64) -> Result<(), String> {
        let entries = match fs::read_dir(self.0.root.join("inbox")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.to_string()),
        };
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_some_and(|ext| ext == "json")
                && state::load::<Value>(&path).ok().and_then(|row| row["created_at"].as_f64()).is_none_or(|at| at <= through)
            {
                remove_file(&path)?;
            }
        }
        Ok(())
    }

    fn interrupt_context_schedules(&self, through: f64) -> Result<(), String> {
        let entries = match fs::read_dir(self.0.root.join("plans/runs")) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.to_string()),
        };
        for entry in entries {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|ext| ext != "json") { continue; }
            let mut receipt: Value = state::load(&path)?;
            if receipt["message_id"].is_string() && receipt["created_at"].as_f64().is_some_and(|at| at <= through)
                && matches!(receipt["state"].as_str(), Some("starting" | "running"))
            {
                receipt["state"] = json!("interrupted");
                receipt["reason"] = json!("asta_context_cleared");
                state::save(&path, &receipt)?;
            }
        }
        Ok(())
    }
}

fn remove_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

fn remove_directory(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}
