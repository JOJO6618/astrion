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
            .any(|(k, v)| !matches!(k.as_str(), "intent" | "target") || !v.is_string())
        {
            return Err("Invalid connection arguments".into());
        }
        let target = args["target"].as_str().ok_or("Missing target")?;
        let host = self.remote_host.as_ref().ok_or("Remote Host unavailable")?;
        let (workspace, root, conv) = self.remote_location(task_id)?;
        if target == astrion_remote_device::DISCONNECT {
            host.disconnect(&workspace, &root, &conv, expected_binding)
                .map_err(|e| e.to_string())?;
            return Ok(json!({"success":true,"disconnected":true}));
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
        host.bind_target(&workspace, &root, candidate, consent, key, &info)
            .await
            .map_err(|e| e.to_string())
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
        name: &str,
        args: &Value,
    ) -> Value {
        if name != "read_file" && !crate::knowledge::is_read_only_tool(name) {
            return json!({"success":false,"error_code":"remote_tool_unavailable","error":"目标工作区未提供此操作。"});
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
                    &json!({"operation":name,"arguments":args,"environment":b.environment}),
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
        "list_remote_workspaces"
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
            | "web_search"
            | "extract_webpage"
    ) || super::schedule_tools::supports(name)
}
