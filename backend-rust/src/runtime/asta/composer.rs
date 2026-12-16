//! Menu queries never select the active workspace or open another conversation.
use super::{Asta, Status};
use crate::{approval::ApprovalPrincipal, interactions::Kind, knowledge::Knowledge};
use serde_json::{Value, json};

impl Asta {
    pub(super) fn composer_workspaces(&self) -> Result<Value, String> {
        let catalog = (self.0.workspaces)()?;
        let rows = catalog
            .workspaces
            .iter()
            .map(|workspace| {
                json!({
                    "id": workspace.id, "name": workspace.label, "path": workspace.path
                })
            })
            .collect::<Vec<_>>();
        Ok(json!({"success":true,"workspaces":rows}))
    }

    pub(super) fn composer_skills(&self) -> Result<Value, String> {
        let root = self.workspace()?.path;
        if let Some(settings) = &self.0.runtime.personalization {
            settings
                .prepare_workspace_skills(&root)
                .map_err(|e| e.to_string())?;
        }
        let knowledge =
            Knowledge::open(&root, self.0.catalog.host_data_dir()).map_err(|e| e.to_string())?;
        let skills = knowledge.composer_menu().map_err(|e| e.to_string())?;
        Ok(json!({"success":true,"skills":skills}))
    }

    // Resolve selections once before accepting the message. Inbox recovery and busy
    // guidance must deliver the same trusted context even if a skill changes later.
    pub(super) fn composer_notice(&self, payload: &Value) -> Result<Option<String>, String> {
        let mut parts = Vec::new();
        if !payload["dispatch_workspace_id"].is_null() {
            let catalog = (self.0.workspaces)()?;
            let target = payload["dispatch_workspace_id"]
                .as_str()
                .and_then(|id| catalog.by_id(id))
                .ok_or("The selected workspace is no longer registered")?;
            if payload["message"]
                .as_str()
                .is_none_or(|s| s.trim().is_empty())
            {
                return Err("A dispatch requires an instruction".into());
            }
            let destination = json!({"workspace_id":target.id,"name":target.label});
            parts.push(format!("[系统通知|dispatch_request]\n用户已在输入栏选择派发任务。请使用 create_workspace_conversation 将本条任务派发到指定工作区，目标为 {destination}。保留要求与相关附件，按真实受理结果告知用户。若该工作区不可用，不得改派到其他工作区。"));
        }
        if !payload["skill_refs"].is_null() {
            let menu = self.composer_skills()?;
            let available = menu["skills"].as_array().ok_or("Skills unavailable")?;
            let refs = payload["skill_refs"]
                .as_array()
                .ok_or("Expected skill references")?;
            if refs.len() > 10
                || refs
                    .iter()
                    .any(|item| !available.iter().any(|entry| entry["path"] == item["path"]))
            {
                return Err("Invalid or disabled skill selection".into());
            }
            for skill in crate::knowledge::composer_skill_messages(
                &self.workspace()?.path,
                self.0.catalog.host_data_dir(),
                &payload["skill_refs"],
            )? {
                parts.push(
                    skill["content"]
                        .as_str()
                        .ok_or("Invalid skill content")?
                        .to_owned(),
                );
            }
        }
        Ok((!parts.is_empty()).then(|| parts.join("\n\n")))
    }

    pub(super) fn running_dispatches(&self) -> Result<Value, String> {
        let catalog = (self.0.workspaces)()?;
        let state = self.state()?.clone();
        let mut store = self.0.runtime.store().map_err(|e| e.message)?;
        let mut rows = Vec::new();
        for id in &state.delegated_tasks {
            let Some(task) = store.tasks.get(id) else {
                continue;
            };
            // A guidance receipt on a human-started task does not confer ownership.
            if !task.asta_dispatched || task.status != Status::Running {
                continue;
            }
            let Some(ws) = catalog.by_id(&task.workspace_id) else {
                continue;
            };
            if store.workspaces.get(&ws.id) != Some(&ws.path) {
                continue;
            }
            let conversation = task.conversation_id.clone();
            let created = task.start.created_at;
            let stopping = task.cancel_requested;
            let title = task
                .start
                .message
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or_default()
                .trim()
                .chars()
                .take(120)
                .collect::<String>();
            let principal = ApprovalPrincipal::new("host", &ws.id).map_err(|e| e.to_string())?;
            let status = if stopping {
                "stopping"
            } else if !store
                .interactions
                .pending(&principal, Kind::Question, Some(&conversation))
                .is_empty()
            {
                "question"
            } else if !store
                .interactions
                .pending(&principal, Kind::Plan, Some(&conversation))
                .is_empty()
                || store
                    .approvals
                    .list_pending(&principal, Some(&conversation))
                    .map_err(|e| e.to_string())?
                    .iter()
                    .any(|approval| approval.needs_human_decision())
            {
                "approval"
            } else {
                "running"
            };
            rows.push(json!({"id":id,"workspace_id":ws.id,"workspace":ws.label,"conversation_id":conversation,
                "title":title,"created_at":created,"status":status}));
        }
        drop(store);
        rows.sort_by(|a, b| {
            b["created_at"]
                .as_f64()
                .partial_cmp(&a["created_at"].as_f64())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(json!({"success":true,"tasks":rows,"conversation_id":state.conversation_id}))
    }
}
