#[path = "remote_media.rs"]
pub(super) mod remote_media;
#[path = "remote_edit.rs"]
pub(super) mod remote_edit;

use super::{
    Runtime,
    approval::{emit_required, task_scope},
    tool_categories,
};
use crate::approval::{ApprovalType, PermissionMode, Status, ToolRequest};
use astrion_remote_device::{
    catalog::{CONNECT, Consent},
    session::Binding,
};
use serde_json::{Value, json};
use std::path::PathBuf;

impl Runtime {
    pub(super) fn attachments_are_local_only(&self, workspace: &str, conversation: &str) -> Result<bool, super::RuntimeError> {
        match &self.remote_host {
            Some(host) => host.binding(workspace, conversation).map(|binding| binding.is_some()).map_err(super::RuntimeError::storage),
            None => Ok(false),
        }
    }
    pub(super) fn remote_location(
        &self,
        task_id: &str,
    ) -> Result<(String, PathBuf, String), String> {
        let store = self.store().map_err(|e| e.message)?;
        let task = store.tasks.get(task_id).ok_or("Task not found")?;
        let root = store
            .workspaces
            .get(&task.workspace_id)
            .ok_or("Workspace unavailable")?;
        Ok((
            task.workspace_id.clone(),
            root.clone(),
            task.conversation_id.clone(),
        ))
    }
    fn connect_enabled(&self, task_id: &str) -> Result<(), String> {
        let categories = self.task_tool_categories(task_id)?;
        if !categories.rows.iter().any(|r| {
            r["id"] == "remote_workspace"
                && r["enabled"] == true
                && tool_categories::category_tool_names(r).any(|n| n == CONNECT)
        }) {
            return Err(tool_categories::DISABLED_MESSAGE.into());
        }
        let store = self.store().map_err(|e| e.message)?;
        task_scope(&store, task_id)?;
        Ok(())
    }
    pub(super) async fn connect_remote(
        &self,
        task_id: &str,
        call_id: &str,
        args: &Value,
        batch: &[Value],
        expected_binding: Option<&str>,
    ) -> Result<Value, String> {
        self.connect_enabled(task_id)?;
        let fields = args.as_object().ok_or("Invalid connection arguments")?;
        if fields
            .iter()
            .any(|(k, v)| match k.as_str() {
                "intent" | "target" => !v.is_string(),
                "destroy_previous" => !v.is_boolean(),
                _ => true,
            })
        {
            return Err("Invalid connection arguments".into());
        }
        let target = args["target"].as_str().ok_or("Missing target")?;
        let destroy_previous = args["destroy_previous"] == true;
        let host = self.remote_host.as_ref().ok_or("Remote Host unavailable")?;
        let (workspace, root, conv) = self.remote_location(task_id)?;
        if target == astrion_remote_device::DISCONNECT {
            let previous = host.disconnect(&workspace, &root, &conv, expected_binding, destroy_previous)
                .map_err(|e| e.to_string())?;
            if destroy_previous && let Some(binding) = &previous {
                self.stop_remote_children(&binding.id, false)?;
            }
            let previous_resources = host.finish_browser_switch(previous, destroy_previous).await;
            return Ok(json!({"success":true,"disconnected":true,"previous_resources":previous_resources}));
        }
        let candidate = host
            .select_target(&workspace, &root, &conv, target, expected_binding)
            .await
            .map_err(|e| e.to_string())?;
        let consent = if let Some(id) = &candidate.pending {
            let request=ToolRequest{tool_call_id:call_id.into(),tool_name:CONNECT.into(),arguments:fields.clone(),
                preview:json!({"summary":format!("{} · {}",candidate.target.device_name,candidate.target.name),"request":id}).as_object().unwrap().clone(),approval_type:ApprovalType::RemoteWorkspace,browser_site:None};
            let item = {
                let mut store = self.store().map_err(|e| e.message)?;
                let (scope, _) = task_scope(&store, task_id)?;
                let item = store
                    .approvals
                    .create(&scope, &request, PermissionMode::Approval, false)
                    .map_err(|e| e.to_string())?;
                emit_required(&mut store, &item)?;
                item
            };
            let item = self.resolve_tool_approval(item, batch).await?;
            if item.status != Status::Approved {
                host.deny_candidate(&candidate).map_err(|e| e.to_string())?;
                return Err("用户未允许连接此远程工作区。".into());
            }
            let mut store = self.store().map_err(|e| e.message)?;
            let (scope, _) = task_scope(&store, task_id)?;
            let claim = store
                .approvals
                .claim_execution(&item.approval_id, &scope, &request, None)
                .map_err(|e| e.to_string())?;
            store
                .approvals
                .consume_execution(claim, &scope, &request, None)
                .map_err(|e| e.to_string())?;
            if item.remember_workspace == Some(true) {
                Consent::Always
            } else {
                Consent::Once
            }
        } else {
            Consent::Always
        };
        self.connect_enabled(task_id)?;
        let (key, info) = host
            .handshake(&candidate)
            .await
            .map_err(|e| e.to_string())?;
        self.connect_enabled(task_id)?;
        let result = host.bind_target(&workspace, &root, candidate, consent, key, &info, destroy_previous)
            .await.map_err(|error| error.to_string())?;
        if destroy_previous && let Some(previous) = expected_binding {
            self.stop_remote_children(previous, false)?;
        }
        Ok(result)
    }
    pub(crate) fn remote_child_targets(&self) -> Vec<Binding> {
        self.sub_agents.as_ref().and_then(|children| children.remote_targets().ok()).unwrap_or_default()
    }

    pub(crate) fn stop_remote_children(&self, binding: &str, terminate: bool) -> Result<(), String> {
        if let Some(children) = &self.sub_agents { children.stop_remote_children(binding, terminate)?; }
        Ok(())
    }

    pub(crate) fn publish_pending_remote_notices(&self) -> Result<(), super::RuntimeError> {
        let Some(host) = &self.remote_host else { return Ok(()) };
        let Some(device) = host.existing_store().map_err(super::RuntimeError::storage)? else {
            return Ok(());
        };
        let mut first_error = None;
        for (workspace, conversation) in device.pending_notice_destinations().map_err(super::RuntimeError::storage)? {
            if let Err(error) = self.publish_remote_disconnects(&workspace, &conversation) {
                first_error.get_or_insert(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
    /// The device DB records disconnect and its notice together. A conversation checkpoint
    /// makes delivery idempotent if the Host restarts before acknowledging that notice.
    pub(crate) fn publish_remote_disconnects(
        &self,
        workspace: &str,
        conversation: &str,
    ) -> Result<(), super::RuntimeError> {
        let Some(host) = &self.remote_host else {
            return Ok(());
        };
        let Some(device) = host
            .existing_store()
            .map_err(super::RuntimeError::storage)?
        else {
            return Ok(());
        };
        let mut store = self.store()?;
        while let Some((id, name, label)) = device
            .next_disconnect_notice(workspace, conversation)
            .map_err(super::RuntimeError::storage)?
        {
            let header = match store.header(workspace, conversation) {
                Ok((header, _)) => header,
                // A deleted conversation has no recipient. Leave storage failures queued for retry.
                Err(error) if error.status == 404 => {
                    device.acknowledge_disconnect(&id).map_err(super::RuntimeError::storage)?;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let revoked = id.strip_prefix("revoked:");
            self.stop_remote_children(revoked.unwrap_or(&id), revoked.is_some()).map_err(super::RuntimeError::storage)?;
            if header["metadata"]["last_remote_disconnect"] != id {
                let (source, text) = if id.starts_with("revoked:") {
                    (
                        "remote_workspace_revoked",
                        format!(
                            "远程工作区 {name} · {label} 的连接许可已撤销。该绑定的项目操作已停用，请明确切换目标。"
                        ),
                    )
                } else {
                    (
                        "remote_workspace_disconnect",
                        format!(
                            "用户已断开远程工作区 {name} · {label}。后续项目操作使用当前对话的本地工作区。"
                        ),
                    )
                };
                let notice = json!({"message_id":id,"role":"user","content":text,"metadata":{"message_source":source,"starts_work":false,"visibility":"compact"}});
                store.append_with_metadata(
                    workspace,
                    conversation,
                    vec![notice.clone()],
                    super::now(),
                    None,
                    None,
                    None,
                    |meta| meta["last_remote_disconnect"] = json!(id),
                )?;
                for task in store.tasks.values_mut().filter(|t| {
                    t.status == super::Status::Running
                        && t.workspace_id == workspace
                        && t.conversation_id == conversation
                }) {
                    super::emit_user_message(task, &text, notice["metadata"].clone());
                    task.remote_notices.push(notice.clone());
                }
            }
            device
                .acknowledge_disconnect(&id)
                .map_err(super::RuntimeError::storage)?;
        }
        Ok(())
    }
    pub(super) fn take_remote_notices(&self, task_id: &str) -> Result<Vec<Value>, String> {
        if self.remote_host.is_none() {
            return Ok(Vec::new());
        }
        let (workspace, _, conversation) = self.remote_location(task_id)?;
        self.publish_remote_disconnects(&workspace, &conversation)
            .map_err(|e| e.message)?;
        let mut store = self.store().map_err(|e| e.message)?;
        Ok(std::mem::take(
            &mut super::writable_task(&mut store, task_id)?.remote_notices,
        ))
    }
    pub(crate) async fn remote_git_view(
        &self,
        workspace: &crate::workspace_catalog::RegisteredWorkspace,
        conversation: &str,
        diff: bool,
        params: &std::collections::HashMap<String, String>,
    ) -> std::io::Result<Option<Value>> {
        let Some(host) = &self.remote_host else {
            return Ok(None);
        };
        let Some(binding) = host.binding(&workspace.id, conversation)? else {
            return Ok(None);
        };
        self.web_metadata(&workspace.id, conversation)
            .map_err(|e| std::io::Error::other(e.message))?;
        let options: std::collections::HashMap<_, _> = params
            .iter()
            .filter(|(key, _)| {
                matches!(key.as_str(), "context" | "context_map" | "fold_context_map")
            })
            .collect();
        let request =
            json!({"operation":if diff {"git_diff"} else {"git_summary"},"options":options});
        let response = host
            .request_bound(
                &workspace.id,
                &workspace.path,
                conversation,
                &binding,
                &request,
            )
            .await;
        if host.binding(&workspace.id, conversation)?.as_ref() != Some(&binding) {
            return Err(std::io::Error::other("Git 查询期间远程工作区已变更。"));
        }
        let mut data = match response {
            Ok(reply) if reply["success"] == true && reply["data"].is_object() => {
                reply["data"].clone()
            }
            _ if !diff => {
                json!({"has_git":false,"binding_error":"目标工作区的 Git 状态暂不可用。"})
            }
            _ => return Err(std::io::Error::other("目标工作区的 Git 差异暂不可用。")),
        };
        data["remote"] = json!({"id":binding.id,"device":binding.target.device_name,"workspace":binding.target.name});
        data["project_name"] = json!(format!(
            "{} · {}",
            binding.target.device_name, binding.target.name
        ));
        Ok(Some(data))
    }
    pub(super) fn remote_binding(&self, task: &str) -> Result<Option<Binding>, String> {
        let Some(host) = &self.remote_host else {
            return Ok(None);
        };
        let (workspace, _, conv) = self.remote_location(task)?;
        host.binding(&workspace, &conv).map_err(|e| e.to_string())
    }
    pub(super) async fn route_bound_tool(
        &self,
        task: &str,
        b: &Binding,
        call_id: &str,
        name: &str,
        args: &Value,
    ) -> Value {
        if name == crate::knowledge::UPDATE_PROJECT_MEMORY && !self.can_edit_settings(task).unwrap_or(false) {
            return json!({"success":false,"error_code":"permission_denied","error":"当前任务没有项目记忆写入权限。"});
        }
        if name != "read_file" && crate::knowledge::tool_access(name).is_none() {
            return json!({"success":false,"error_code":"remote_tool_unavailable","tool":name,"error":format!("当前版本尚不支持在远程工作区执行 {name}。")});
        }
        let result = async {
            let (workspace, root, conv) = self.remote_location(task)?;
            self.remote_host
                .as_ref()
                .ok_or("Remote Host unavailable")?
                .request_bound(
                    &workspace,
                    &root,
                    &conv,
                    b,
                    &json!({"operation":name,"arguments":args,"environment":b.environment,"binding_id":b.id,"operation_id":format!("{task}/{call_id}")}),
                )
                .await
                .map_err(|e| e.to_string())
        }
        .await;
        result.unwrap_or_else(|error:String|json!({"success":false,"error_code":"remote_unavailable","error":error}))
    }
}

/// Unknown or new project tools must never fall through to the controller.
pub(super) fn local_while_connected(name: &str) -> bool {
    matches!(
        name,
        "astrion_echo"
            | "list_remote_workspaces"
            | "connect_remote_workspace"
            | "load_tools"
            | "todo_create"
            | "todo_update_task"
            | "conversation_search"
            | "conversation_review"
            | "manage_personalization"
            | "update_memory"
            | "send_message_to_user_async"
            | "request_user_input_async"
            | "submit_plan"
            | "activate_workflow"
            | "report_workflow_stage"
            | "choose_workflow_branch"
            | "deactivate_workflow"
            | "get_workflow_status"
            | "list_workflows"
            | "create_sub_agent"
            | "send_message_to_sub_agent"
            | "answer_sub_agent_question"
            | "get_sub_agent_status"
            | "stop_sub_agent"
            | "terminate_sub_agent"
            | "web_search"
            | "extract_webpage"
    ) || super::schedule_tools::supports(name)
}
