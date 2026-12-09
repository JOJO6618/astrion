//! Bind process resources to the accepted task and expose the existing Host REST views.

use std::{io, path::Path};
#[cfg(test)]
use std::fs;

use axum::{
    Extension, Json, Router,
    extract::{Path as RoutePath, Query, State},
    http::{StatusCode, header::{CACHE_CONTROL, HeaderName}},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    approval::{ApprovalPrincipal, ApprovalType, ExecutionMode, PermissionMode, Status as ApprovalStatus, ToolRequest},
    catalog::CatalogSource,
    process_runtime::{self, Invocation, MonitorStage, Network, Owner, SandboxAccess, Scope, terminal_allowed, tools_category},
    tools::read_file::ReadFile,

    web_auth::BrowserSession,
    workspace_catalog::RegisteredWorkspace,
};

use super::{ModelConfig, Origin, Runtime, RuntimeError, Status, TaskAdmission, TaskApprovalSettings,
    approval::{claim_process_approval, create_process_approval, task_scope}, emit_user_message, goals::verify_conversation_root, iso_time, now,
    store::Store, sub_agent_execution::notice_model, resolve_task_approval_settings, verify_workspace_binding,
    versioning::ActorCapture, writable_task};

const HOST: &str = "host";
const MONITOR_CHARS: usize = 60_000;

type Reply = (StatusCode, [(HeaderName, &'static str); 1], Json<Value>);

struct RemoteProcessCancellation {
    host: crate::remote_host::RemoteHost,
    workspace: String,
    root: std::path::PathBuf,
    conversation: String,
    binding: astrion_remote_device::session::Binding,
    job: Uuid,
    finished: bool,
}

impl Drop for RemoteProcessCancellation {
    fn drop(&mut self) {
        if self.finished { return; }
        let (host, workspace, root, conversation, binding, job) = (self.host.clone(), self.workspace.clone(),
            self.root.clone(), self.conversation.clone(), self.binding.clone(), self.job);
        tokio::spawn(async move {
            let request = json!({"operation":"process_cancel","binding_id":binding.id,"job":job});
            for delay in [0, 1, 4] {
                if delay > 0 { tokio::time::sleep(std::time::Duration::from_secs(delay)).await; }
                if host.request_bound(&workspace, &root, &conversation, &binding, &request).await
                    .is_ok_and(|reply| reply["success"] == true) { break; }
            }
        });
    }
}

impl Runtime {
    /// Called once with the trusted Host deployment configuration path.
    pub fn configure_host_processes(&self, deploy: &Path) -> Result<(), RuntimeError> {
        let mut store = self.store()?;
        let data = store.data_dir.clone();
        store.process_resources.configure(deploy, &data).map_err(RuntimeError::storage)?;
        if let Some(host) = &self.remote_host { host.configure_target_processes(deploy, &data).map_err(RuntimeError::storage)?; }
        Ok(())
    }

    /// Called only by the normal main Agent, after selecting its fixed tools.
    pub(super) fn process_tool_schemas(&self, task_id: &str, categories: &[Value]) -> Result<Vec<Value>, String> {
        let store = self.store().map_err(|error| error.message)?;
        let Ok((scope, _)) = live_scope(&store, task_id) else { return Ok(Vec::new()); };
        let remote = self.remote_host.as_ref().map(|host| host.binding(&scope.owner.workspace_id, &scope.owner.conversation))
            .transpose().map_err(|error| error.to_string())?.flatten();
        if remote.as_ref().map_or_else(|| !store.process_resources.available_mode(scope.mode), |binding| !binding.process_available) {
            return Ok(Vec::new());
        }
        let allow_terminal = terminal_allowed(&store.data_dir).unwrap_or(false);
        let names: std::collections::HashSet<_> = categories.iter()
            .filter(|row| row["id"] == "terminal_realtime" || row["id"] == "terminal_command")
            .flat_map(|row| super::tool_categories::category_tool_names(row).filter(|name| {
                row["id"] == "terminal_command" || allow_terminal || *name == "sleep"
            }))
            .collect();
        let full_access = scope.mode == ExecutionMode::Sandbox && (scope.approval_required || scope.access.write)
            && remote.as_ref().map_or_else(|| store.process_resources.available_mode(ExecutionMode::Direct), |binding|
                binding.environment.execution_mode == "sandbox" && binding.policy.allow_single_full_access);
        Ok(process_runtime::schemas().into_iter().filter(|tool| {
            tool["function"]["name"].as_str().is_some_and(|name| names.contains(name))
        }).map(|mut tool| {
            if !full_access && tool["function"]["name"] == "run_command"
                && let Some(properties) = tool["function"]["parameters"]["properties"].as_object_mut()
            {
                properties.shift_remove("request_full_access");
                properties.shift_remove("full_access_reason");
            }
            tool
        }).collect())
    }

    pub(super) async fn execute_remote_process_tool(
        &self, task_id: &str, binding: &astrion_remote_device::session::Binding,
        call_id: &str, name: &str, arguments: &Value, batch: &[Value],
    ) -> Value {
        use astrion_remote_device::edit_authorization::FileVersion;
        let run = async {
            let invocation = Invocation::parse(name, arguments).map_err(str::to_owned)?;
            if let Invocation::Sleep { wait } = invocation {
                tokio::time::sleep(wait).await;
                return Ok(json!({"success":true,"message":format!("Waited {} seconds", wait.as_secs_f64())}));
            }
            if !binding.process_available { return Err("目标机未提供原生进程执行能力。".into()); }
            let (workspace, root, conversation) = self.remote_location(task_id)?;
            let host = self.remote_host.as_ref().ok_or("远程 Host 不可用。")?;
            let permission = {
                let store = self.store().map_err(|error| error.message)?;
                let (_, settings) = task_scope(&store, task_id)?;
                settings.process_modes().ok_or("无效的进程操作权限。")?.0
            };
            let direct = binding.environment.execution_mode == "direct";
            let mode = if direct { ExecutionMode::Direct } else { ExecutionMode::Sandbox };
            let full = matches!(invocation, Invocation::Command { full_access:true, .. });
            binding.policy.check(direct, full).map_err(|error| error.to_string())?;
            if full && direct || permission == PermissionMode::ReadOnly
                && (direct || full || invocation.declares_writes()
                    || matches!(invocation, Invocation::Open { .. } | Invocation::Reset { .. } | Invocation::Input { .. }))
            {
                return Err("当前权限不允许该进程操作。".into());
            }
            let approval_required = full || matches!(permission, PermissionMode::Approval | PermissionMode::AutoApproval)
                && invocation_needs_approval(&invocation, mode);
            if approval_required {
                let request = ToolRequest {
                    tool_call_id: call_id.into(), tool_name: name.into(),
                    arguments: arguments.as_object().ok_or("进程参数必须是对象。")?.clone(),
                    preview: json!({"command":arguments["command"],"session_name":arguments["session_name"],
                        "modified_files":arguments["modified_files"],"full_access_reason":arguments["full_access_reason"],
                        "remote_source":{"device":binding.target.device_name,"workspace":binding.target.name,"binding":binding.id}
                    }).as_object().unwrap().clone(),
                    approval_type: if full { ApprovalType::FullAccess } else if direct { ApprovalType::DirectExecution } else { ApprovalType::SandboxWrite },
                    browser_site:None,
                };
                let item = {
                    let mut store = self.store().map_err(|error| error.message)?;
                    create_process_approval(&mut store, task_id, &request)?
                };
                let item = self.resolve_tool_approval(item, batch).await?;
                if item.status != ApprovalStatus::Approved {
                    return Ok(failure(item.reason.as_deref().unwrap_or("远程进程操作未获批准。")));
                }
                let mut store = self.store().map_err(|error| error.message)?;
                claim_process_approval(&mut store, task_id, &request, &item, batch)?;
            }
            if matches!(invocation, Invocation::Command { background:true, .. }) {
                host.mark_process_notices(&binding.id, true);
            }
            let job = Uuid::new_v4();
            let mut pending = RemoteProcessCancellation {
                host: host.clone(), workspace: workspace.clone(), root: root.clone(), conversation: conversation.clone(),
                binding: binding.clone(), job, finished: false,
            };
            let params = json!({"tool":name,"call":arguments,"job":job,"write":full || permission == PermissionMode::Unrestricted
                || approval_required && matches!(invocation, Invocation::Command { .. })});
            let operation_id = format!("{task_id}/{call_id}");
            let mut start = Err("目标端未确认接收进程请求。".to_owned());
            for delay in [0, 1, 3] {
                if delay > 0 { tokio::time::sleep(std::time::Duration::from_secs(delay)).await; }
                {
                    let store = self.store().map_err(|error| error.message)?;
                    task_scope(&store, task_id)?;
                }
                start = self.send_approved_remote_change(task_id, binding, &operation_id,
                    "remote_process", &params, FileVersion::Missing).await;
                if start.is_ok() { break; }
            }
            let mut reply = start?;
            let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3650);
            while reply["pending"] == true {
                if tokio::time::Instant::now() >= deadline { return Err("目标进程结果超时。".into()); }
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                {
                    let store = self.store().map_err(|error| error.message)?;
                    task_scope(&store, task_id)?;
                }
                let poll = json!({"operation":"process_result","binding_id":binding.id,"job":job});
                let mut response = Err(io::Error::other("远程进程结果不可用。"));
                for delay in [0, 1, 3] {
                    if delay > 0 { tokio::time::sleep(std::time::Duration::from_secs(delay)).await; }
                    {
                        let store = self.store().map_err(|error| error.message)?;
                        task_scope(&store, task_id)?;
                    }
                    response = host.request_bound(&workspace, &root, &conversation, binding, &poll).await;
                    if response.is_ok() { break; }
                }
                reply = response.map_err(|error| error.to_string())?;
            }
            pending.finished = true;
            let result = if reply["result"].is_object() { &mut reply["result"] } else { &mut reply };
            self.mirror_remote_process_edit(&workspace, &root, &conversation, binding, result).await;
            Ok(reply)
        };
        run.await.unwrap_or_else(|error: String| failure(error))
    }

    pub(super) async fn execute_process_tool(
        &self, task_id: &str, call_id: &str, name: &str, arguments: Value, batch: &[Value],
    ) -> Result<Value, String> {
        let interrupt = self.guidance_interrupt(task_id)?;
        let mut arguments=arguments;
        {
            let store=self.store().map_err(|e|e.message)?;
            if store.tasks.get(task_id).is_some_and(|task|task.asta) {
                if name!="run_command" {return Ok(failure("This process tool is not available to Asta"));}
                let activity=arguments["activity"].as_str().filter(|value|matches!(*value,"read"|"write"|"search"|"execute"));
                if activity.is_none() { return Ok(failure("activity must be read, write, search, or execute")); }
                if let Some(fields)=arguments.as_object_mut(){fields.remove("activity");}
            }
        }
        let invocation = match Invocation::parse(name, &arguments) {
            Ok(invocation) => invocation,
            Err(error) => return Ok(failure(error)),
        };
        let Some(category) = tools_category(name) else { return Ok(failure("Unknown process tool")) };
        let admitted_scope = {
            let store = self.store().map_err(|error| error.message)?;
            match process_admission(&store, task_id, name, category) {
                Ok(scope) => scope,
                Err(error) => return Ok(failure(error)),
            }
        };
        let full_access = matches!(invocation, Invocation::Command { full_access: true, .. });
        if full_access && (admitted_scope.mode != ExecutionMode::Sandbox
            || !(admitted_scope.approval_required || admitted_scope.access.write)
            || !self.host_direct_execution_available())
        {
            return Ok(failure("The current scope cannot request full access for a command"));
        }
        if invocation.declares_writes() && !(full_access || admitted_scope.access.write || admitted_scope.approval_required) {
            return Ok(failure("modified_files requires command write permission"));
        }
        let needs_approval = full_access || admitted_scope.approval_required && invocation_needs_approval(&invocation, admitted_scope.mode);
        let approved = if needs_approval {
            let request = ToolRequest {
                tool_call_id: call_id.to_owned(),
                tool_name: name.to_owned(),
                arguments: arguments.as_object().expect("validated invocation").clone(),
                preview: json!({"command":arguments["command"],"session_name":arguments["session_name"],
                    "full_access_reason":arguments["full_access_reason"],"modified_files":arguments["modified_files"]})
                    .as_object().expect("preview object").clone(),
                approval_type: if full_access {
                    ApprovalType::FullAccess
                } else if admitted_scope.mode == ExecutionMode::Direct {
                    ApprovalType::DirectExecution
                } else {
                    ApprovalType::SandboxWrite
                },
                browser_site: None,
            };
            let item = {
                let mut store = self.store().map_err(|error| error.message)?;
                create_process_approval(&mut store, task_id, &request)?
            };
            let item = self.resolve_tool_approval(item, batch).await?;
            if item.status == ApprovalStatus::Expired && interrupt.is_cancelled() {
                return Ok(super::guidance::interrupted_tool());
            }
            if item.status != ApprovalStatus::Approved {
                return Ok(failure(item.reason.as_deref().unwrap_or("该进程操作未获批准。")));
            }
            Some((request, item, batch.to_vec()))
        } else {
            None
        };
        let runtime = self.clone();
        let task_id = task_id.to_owned();
        let name = name.to_owned();
        let admission_interrupt = interrupt.clone();
        let started = tokio::task::spawn_blocking(move || {
            let mut store = runtime.store().map_err(|error| error.message)?;
            if admission_interrupt.is_cancelled() {
                return Ok(process_runtime::Operation::Ready(super::guidance::interrupted_tool()));
            }
            let mut scope = process_admission(&store, &task_id, &name, category)?;
            if scope != admitted_scope {
                return Err("Task process authority changed after approval".into());
            }
            if let Some((request, item, batch)) = approved {
                claim_process_approval(&mut store, &task_id, &request, &item, &batch)?;
                scope.access.write = matches!(&invocation, Invocation::Command { .. });
                if full_access {
                    scope.mode = ExecutionMode::Direct;
                }
            } else if full_access || scope.approval_required && invocation_needs_approval(&invocation, scope.mode) {
                return Err("Required process approval is unavailable".into());
            }
            scope.approval_required = false;
            let attachments = if scope.mode == ExecutionMode::Sandbox
                && matches!(invocation, Invocation::Command { .. } | Invocation::Open { .. } | Invocation::Reset { .. })
            {
                super::file_attachments::for_process(&store, &scope.owner.workspace_id, &scope.owner.conversation)
                    .map_err(|error| error.message)?
            } else {
                Vec::new()
            };
            let capture = if invocation.declares_writes() {
                ActorCapture::for_main(&store, &task_id).map_err(|error| error.message)?
            } else {
                None
            };
            store.process_resources.start_with_attachments(scope, invocation, &attachments, capture.map(ActorCapture::into_process_capture))
                .map_err(|error| error.to_string())
        }).await.map_err(|_| "Process admission interrupted".to_owned())?;
        let operation = match started {
            Ok(operation) => operation,
            Err(error) => return Ok(failure(error)),
        };
        let (result, consumed) = operation.finish_with_interrupt(&interrupt).await;
        if let Some((owner, id)) = consumed {
            self.store().map_err(|error| error.message)?.process_resources.consume(&owner, &id);
        }
        Ok(result)
    }

    /// Stop user-visible background jobs in one conversation, then mark all of
    /// its terminal records as notified. Persistent shells have their own lifecycle.
    pub fn stop_conversation_processes(&self, workspace: &str, conversation: &str) -> Result<usize, RuntimeError> {
        let mut store = self.store()?;
        verify_workspace_binding(&store, workspace, None)?;
        let owner = Owner { user: HOST.into(), workspace_id: workspace.into(), workspace: store.workspaces[workspace].clone(), conversation: conversation.into(), actor: None };
        Ok(store.process_resources.stop_background(&owner))
    }

    /// Call under the existing mutation lock for deletion or workspace detachment.
    pub(super) fn close_process_scope(store: &mut Store, workspace: &str, conversation: Option<&str>) {
        store.process_resources.close_conversation(workspace, conversation);
    }

    pub fn shutdown_process_resources(&self) -> Result<(), RuntimeError> {
        self.store()?.process_resources.shutdown();
        Ok(())
    }

    pub(super) fn conversation_has_background(store: &Store, workspace: &str, conversation: &str) -> bool {
        store.workspaces.get(workspace).is_some_and(|path| store.process_resources.has_pending(&Owner {
            user: HOST.into(), workspace_id: workspace.into(), workspace: path.clone(), conversation: conversation.into(), actor: None,
        }))
    }

    pub(super) fn process_notices_waiting(
        &self, workspace: &RegisteredWorkspace, conversation: &str,
    ) -> Result<bool, RuntimeError> {
        let store = self.store()?;
        verify_workspace_binding(&store, &workspace.id, Some(&workspace.path))?;
        let owner = registered_owner(workspace, conversation);
        Ok(store.process_resources.has_notices(&owner))
    }

    /// Drive ready Host process notifications independently of browser polling.
    /// The ownership comes from admitted processes, not from scanned documents
    /// or user-supplied IDs. Admission and consumption are still atomic with
    /// the inline and HTTP paths inside `dispatch_process_notice`.
    pub fn poll_idle_process_notices(&self, catalog: &CatalogSource, fixed: Option<&ModelConfig>) -> Result<(), RuntimeError> {
        let candidates = {
            let store = self.store()?;
            if store.shutting_down { return Ok(()); }
            store.process_resources.ready_notice_owners().into_iter().filter(|owner| {
                owner.user == HOST
                    && store.workspaces.get(&owner.workspace_id) == Some(&owner.workspace)
                    && !store.tasks.values().any(|task| task.workspace_id == owner.workspace_id
                        && task.conversation_id == owner.conversation && task.status == Status::Running)
            }).collect::<Vec<_>>()
        };
        for owner in candidates {
            let principal = ApprovalPrincipal::new(HOST, &owner.workspace_id).map_err(RuntimeError::storage)?;
            let workspace = RegisteredWorkspace {
                id: owner.workspace_id, path: owner.workspace, label: String::new(),
            };
            // A stale scope, paused goal or currently unavailable model must
            // not block delivery to other conversations. A later tick can retry.
            let _ = self.poll_process_notices(&workspace, &owner.conversation, principal, catalog, fixed);
        }
        Ok(())
    }

    pub(super) fn poll_process_notices(
        &self, workspace: &RegisteredWorkspace, conversation: &str, principal: ApprovalPrincipal,
        catalog: &CatalogSource, fixed: Option<&ModelConfig>,
    ) -> Result<(), RuntimeError> {
        if principal.workspace_id() != workspace.id { return Err(RuntimeError::session_not_found()); }
        if self.process_notices_waiting(workspace, conversation)? {
            let (document, _) = self.store()?.header(&workspace.id, conversation)?;
            let model = notice_model(&document["metadata"], catalog, fixed)?;
            let settings = resolve_task_approval_settings(principal, catalog)?;
            self.dispatch_process_notice(workspace, conversation, model, settings)?;
        }
        Ok(())
    }

    pub(super) fn dispatch_process_notice(
        &self, workspace: &RegisteredWorkspace, conversation: &str, model: ModelConfig,
        approval: TaskApprovalSettings,
    ) -> Result<Option<Value>, RuntimeError> {
        let mut store = self.store()?;
        let Some(owner) = request_owner(&store, workspace, Some(conversation))? else { return Ok(None); };
        if store.tasks.values().any(|task| task.workspace_id == owner.workspace_id
            && task.conversation_id == owner.conversation && task.status == Status::Running)
        {
            return Ok(None);
        }
        let notices = store.process_resources.take_notices(&owner);
        let Some((trigger, preceding)) = notices.split_last() else { return Ok(None); };
        let timestamp = now();
        let english = crate::web_assets::personalization::english(&store.data_dir);
        let preceding = preceding.iter().map(|notice| notice_message(notice, timestamp, english))
            .collect::<Vec<_>>();
        let message = notice_message(trigger, timestamp, english);
        let payload = json!({"conversation_id":owner.conversation,"message":message["content"],
            "model_key":model.key(),"message_source":"background_command"});
        let tools = store.workspace_tools.get(&workspace.id).unwrap_or(&self.tools).clone();
        let admission = TaskAdmission { exclusive_workspace:false, title:None, metadata:None,
            first_submission: None,
            new_conversation_id:None, user_message_metadata:Some(message["metadata"].clone()),
            tools:std::sync::Arc::new(tools) };
        let result = self.admit_goal_task_with_notice(&mut store, &workspace.id, &payload, &model,
            admission, Some(approval), Origin::Automatic, super::AdmissionNotices { preceding: &preceding, ..Default::default() });
        match result {
            Ok(admitted) => {
                drop(store);
                Ok(Some(self.spawn_admitted(admitted, model)))
            }
            Err(error) => {
                store.process_resources.restore_notices(&owner, &notice_ids(&notices));
                if error.status == 409 { Ok(None) } else { Err(error) }
            }
        }
    }

    pub(super) async fn drain_process_notices(&self, task: &str, preceding: Option<Value>) -> Result<Vec<Value>, String> {
        let local = self.drain_local_process_notices(task, preceding.clone())?;
        if !local.is_empty() { return Ok(local); }
        let Some(host) = &self.remote_host else { return Ok(Vec::new()); };
        let Ok((workspace, root, conversation)) = self.remote_location(task) else { return Ok(Vec::new()); };
        if !host.binding(&workspace, &conversation).ok().flatten().is_some_and(|binding| host.process_notices_pending(&binding.id)) {
            return Ok(Vec::new());
        }
        let workspace = RegisteredWorkspace { id: workspace, path: root, label: String::new() };
        let notices = self.remote_notices(&workspace, &conversation).await;
        if notices.is_empty() { return Ok(Vec::new()); }
        let ids = notice_ids(&notices);
        let updated = {
            let mut store = self.store().map_err(|error| error.message)?;
            live_owner(&store, task)?;
            let messages = new_remote_notice_messages(&store, &workspace, &conversation, &notices)
                .map_err(|error| error.message)?;
            if !messages.is_empty() {
                let durable = preceding.into_iter().chain(messages.iter().cloned()).collect();
                store.append_messages(&workspace.id, &conversation, durable, now(), None, None).map_err(|error| error.message)?;
                let task = writable_task(&mut store, task)?;
                for message in &messages {
                    emit_user_message(task, message["content"].as_str().unwrap_or_default(), message["metadata"].clone());
                }
                task.checkpoint_events();
            }
            messages.into_iter().map(|message| json!({"role":"user","content":message["content"]})).collect()
        };
        self.ack_remote_notices(&workspace, &conversation, ids).await;
        Ok(updated)
    }

    async fn mirror_remote_process_edit(&self, workspace: &str, root: &Path, conversation: &str,
        binding: &astrion_remote_device::session::Binding, result: &mut Value,
    ) {
        let Some(archive) = result.as_object_mut().and_then(|object| object.remove("edit_archive")) else { return; };
        let Some(operation) = archive["operation_id"].as_str() else { return; };
        let copied = self.copy_remote_archive(workspace, root, conversation, binding, operation, &archive).await;
        match copied {
            Ok(files) => {
                let source = json!({"device":binding.target.device_name,"workspace":binding.target.name,"binding":binding.id});
                if let Some((task, _)) = operation.split_once('/') && let Ok(mut store) = self.store()
                    && store.tasks.get(task).is_some_and(|current| current.workspace_id == workspace && current.conversation_id == conversation)
                    && let Err(error) = super::modify_history::record_remote(&mut store, task, source, files)
                {
                    result["versioning_error"] = json!(error.message);
                }
            }
            Err(error) => result["versioning_error"] = json!(error),
        }
    }

    async fn remote_notices(&self, workspace: &RegisteredWorkspace, conversation: &str) -> Vec<Value> {
        let Some(host) = &self.remote_host else { return Vec::new(); };
        let Some(binding) = host.binding(&workspace.id, conversation).ok().flatten().filter(|binding| binding.process_available)
            else { return Vec::new(); };
        let Ok(Some(mut reply)) = self.fetch_remote_process_state(workspace, Some(conversation), json!({"action":"notices"})).await
            else { return Vec::new(); };
        host.mark_process_notices(&binding.id, reply["has_pending"] == true);
        let mut notices = reply["notices"].take().as_array().cloned().unwrap_or_default();
        for notice in &mut notices {
            self.mirror_remote_process_edit(&workspace.id, &workspace.path, conversation, &binding, notice).await;
        }
        notices
    }

    async fn ack_remote_notices(&self, workspace: &RegisteredWorkspace, conversation: &str, ids: Vec<String>) {
        let _ = self.fetch_remote_process_state(workspace, Some(conversation), json!({"action":"ack_notices","ids":ids})).await;
    }

    pub async fn poll_idle_remote_process_notices(&self, catalog: &CatalogSource, fixed: Option<&ModelConfig>) {
        let Some(host) = &self.remote_host else { return; };
        let Ok(bindings) = host.active_process_bindings() else { return; };
        let candidates = {
            let Ok(store) = self.store() else { return; };
            if store.shutting_down { return; }
            bindings.into_iter().filter_map(|(id, conversation)| {
                if task_is_running(&store, &id, &conversation) { return None; }
                let path = store.workspaces.get(&id)?.clone();
                Some((RegisteredWorkspace { id, path, label: String::new() }, conversation))
            }).collect::<Vec<_>>()
        };
        let mut pending = tokio::task::JoinSet::new();
        for (workspace, conversation) in candidates {
            if pending.len() >= 6 { pending.join_next().await; }
            let (runtime, catalog, fixed) = (self.clone(), catalog.clone(), fixed.cloned());
            pending.spawn(async move {
                let notices = runtime.remote_notices(&workspace, &conversation).await;
                if notices.is_empty() { return; }
                if runtime.dispatch_remote_process_notices(&workspace, &conversation, &notices, &catalog, fixed.as_ref())
                    .is_ok_and(|durable| durable)
                {
                    runtime.ack_remote_notices(&workspace, &conversation, notice_ids(&notices)).await;
                }
            });
        }
        while pending.join_next().await.is_some() {}
    }

    fn dispatch_remote_process_notices(
        &self, workspace: &RegisteredWorkspace, conversation: &str, notices: &[Value],
        catalog: &CatalogSource, fixed: Option<&ModelConfig>,
    ) -> Result<bool, RuntimeError> {
        let mut store = self.store()?;
        if store.shutting_down || task_is_running(&store, &workspace.id, conversation) { return Ok(false); }
        let messages = new_remote_notice_messages(&store, workspace, conversation, notices)?;
        let Some((message, preceding)) = messages.split_last() else { return Ok(true); };
        let (document, _) = store.header(&workspace.id, conversation)?;
        let model = notice_model(&document["metadata"], catalog, fixed)?;
        let principal = ApprovalPrincipal::new(HOST, &workspace.id).map_err(RuntimeError::storage)?;
        let approval = resolve_task_approval_settings(principal, catalog)?;
        let payload = json!({"conversation_id":conversation,"message":message["content"],
            "model_key":model.key(),"message_source":"background_command"});
        let tools = store.workspace_tools.get(&workspace.id).unwrap_or(&self.tools).clone();
        let admission = TaskAdmission { exclusive_workspace:false, title:None, metadata:None,
            first_submission:None, new_conversation_id:None, user_message_metadata:Some(message["metadata"].clone()),
            tools:std::sync::Arc::new(tools) };
        let admitted = self.admit_goal_task_with_notice(&mut store, &workspace.id, &payload, &model,
            admission, Some(approval), Origin::Automatic, super::AdmissionNotices { preceding, ..Default::default() })?;
        drop(store);
        self.spawn_admitted(admitted, model);
        Ok(true)
    }

    /// Persist notices under the same writer lock as the active task.
    fn drain_local_process_notices(&self, task_id: &str, preceding: Option<Value>) -> Result<Vec<Value>, String> {
        let mut store = self.store().map_err(|error| error.message)?;
        let Ok(owner) = live_owner(&store, task_id) else { return Ok(Vec::new()); };
        let notices = store.process_resources.take_notices(&owner);
        if notices.is_empty() { return Ok(Vec::new()); }
        let timestamp = now();
        let english = crate::web_assets::personalization::english(&store.data_dir);
        let messages = notices.iter().map(|notice| notice_message(notice, timestamp, english)).collect::<Vec<_>>();
        let durable = preceding.into_iter().chain(messages.iter().cloned()).collect();
        if let Err(error) = store.append_messages(&owner.workspace_id, &owner.conversation, durable, timestamp, None, None) {
            store.process_resources.restore_notices(&owner, &notice_ids(&notices));
            return Err(error.message);
        }
        let task = writable_task(&mut store, task_id)?;
        for message in &messages {
            emit_user_message(task, message["content"].as_str().unwrap_or_default(), message["metadata"].clone());
        }
        task.checkpoint_events();
        Ok(messages.into_iter().map(|message| json!({"role":"user","content":message["content"]})).collect())
    }

    pub(crate) async fn fetch_remote_process_state(
        &self, workspace: &RegisteredWorkspace, conversation: Option<&str>, mut request: Value,
    ) -> Result<Option<Value>, RuntimeError> {
        let (Some(host), Some(conversation)) = (&self.remote_host, conversation) else { return Ok(None); };
        let Some(binding) = host.binding(&workspace.id, conversation).map_err(RuntimeError::storage)? else { return Ok(None); };
        if !binding.process_available {
            return Ok(Some(match request["action"].as_str() {
                Some("terminals") => json!({"sessions":[],"active":null,"total":0}),
                Some("background_list") => json!({"success":true,"data":[]}),
                _ => return Err(RuntimeError::new(409, "目标机未提供进程执行能力。")),
            }));
        }
        {
            let store = self.store()?;
            request_owner(&store, workspace, Some(conversation))?.ok_or_else(missing_conversation)?;
            if request["action"] == "terminals" || request["action"] == "terminal_output" {
                check_terminal_policy(&store.data_dir)?;
            }
        }
        request["operation"] = json!("process_state");
        request["binding_id"] = json!(binding.id);
        let mut reply = host.request_bound(&workspace.id, &workspace.path, conversation, &binding, &request)
            .await.map_err(io_status)?;
        if reply["success"] == false {
            return Err(RuntimeError::new(503, reply["error"].as_str().unwrap_or("目标进程状态不可用。")));
        }
        if request["action"] == "background_list" {
            if let Some(rows) = reply["data"].as_array_mut() {
                for row in rows { row["conversation_id"] = json!(conversation); }
            }
        } else if request["action"] == "background_detail" {
            reply["data"]["conversation_id"] = json!(conversation);
        } else if request["action"] == "background_cancel" {
            self.mirror_remote_process_edit(&workspace.id, &workspace.path, conversation, &binding, &mut reply["data"]).await;
        }
        Ok(Some(reply))
    }

    /// Generate an opaque display ID distinct from any model-supplied tool call ID.
    pub(super) fn process_monitor_id() -> String { format!("tool_{}", Uuid::new_v4().simple()) }

    /// Read through the existing capability, then recheck the task before caching.
    pub(super) async fn capture_process_monitor(
        &self, task_id: &str, id: &str, stage: MonitorStage, tool: &str, args: &Value,
    ) -> Option<Value> {
        let key = match tool { "read_file" => "path", "write_file" | "edit_file" => "file_path", _ => return None };
        let path = args[key].as_str()?.to_owned();
        let id = id.to_owned();
        let task_id = task_id.to_owned();
        let runtime = self.clone();
        tokio::task::spawn_blocking(move || {
            let (owner, root, data) = {
                let store = runtime.store().ok()?;
                let task = store.tasks.get(&task_id)?;
                let owner = live_owner(&store, &task_id).ok()?;
                (owner.clone(), task.execution_root.clone().unwrap_or(owner.workspace), store.data_dir.clone())
            };
            let file = ReadFile::open(&root, &data).ok()?;
            let result = file.execute(&json!({"path":path,"max_chars":MONITOR_CHARS}));
            let content = result["content"].as_str().filter(|content| !content.is_empty())?;
            let snapshot = json!({"path":result["path"],"content":content,"lines":content.lines().count()});
            let mut store = runtime.store().ok()?;
            if live_owner(&store, &task_id).ok()? != owner { return None; }
            store.process_resources.record_monitor(owner, &id, stage, snapshot.clone());
            Some(snapshot)
        }).await.ok().flatten()
    }
}

fn process_admission(
    store: &Store, task_id: &str, name: &str, category: &str,
) -> Result<Scope, String> {
    let (scope, metadata) = live_scope(store, task_id)?;
    if !store.process_resources.available_mode(scope.mode) {
        return Err("The selected Host execution environment is unavailable".into());
    }
    if store.tasks.get(task_id).is_some_and(|task|task.asta) {
        return if name=="run_command" {Ok(scope)} else {Err("This process tool is unavailable to Asta".into())};
    }
    let categories = super::tool_categories::effective_categories(
        &store.data_dir, &metadata["runtime_tool_category_overrides"],
    )?;
    if !categories.rows.iter().any(|row| row["id"] == category && row["enabled"] == true
        && super::tool_categories::category_tool_names(row).any(|tool| tool == name))
    {
        return Err(super::tool_categories::DISABLED_MESSAGE.into());
    }
    Ok(scope)
}

pub(super) fn invocation_needs_approval(invocation: &Invocation, mode: ExecutionMode) -> bool {
    match invocation {
        Invocation::Open { .. } | Invocation::Close { .. } | Invocation::Reset { .. } | Invocation::List => true,
        Invocation::Command { command, .. } => mode == ExecutionMode::Direct
            || invocation.declares_writes() || !readonly_command(command),
        Invocation::Input { .. } => mode == ExecutionMode::Direct,
        _ => false,
    }
}

// Classify only commands that can start immediately in the native read-only
// sandbox. A permissive match never changes the Seatbelt write rules.
fn readonly_command(command: &str) -> bool {
    if command.contains(['\r', '\n', ';', '>', '<', '`', '&']) || command.contains("$(") {
        return false;
    }
    let lower = command.to_ascii_lowercase();
    if [".env", ".ssh", ".aws", "token", "secret", "-exec", "-delete", "-ok"]
        .iter().any(|word| lower.contains(word)) {
        return false;
    }
    command.split('|').all(|segment| {
        let mut words = segment.split_whitespace();
        match words.next() {
            Some("ls" | "pwd" | "tree" | "cat" | "head" | "tail" | "grep" | "rg"
                | "wc" | "du" | "stat" | "file" | "find" | "echo" | "printf" | "cut" | "tr" | "uniq") => true,
            Some("git") => matches!(words.next(), Some("status" | "log" | "diff" | "show" | "rev-parse")),
            Some("sed") => words.next() == Some("-n"),
            _ => false,
        }
    })
}

fn task_is_running(store: &Store, workspace: &str, conversation: &str) -> bool {
    store.tasks.values().any(|task| task.workspace_id == workspace && task.conversation_id == conversation && task.status == Status::Running)
}

fn new_remote_notice_messages(store: &Store, workspace: &RegisteredWorkspace, conversation: &str, notices: &[Value]) -> Result<Vec<Value>, RuntimeError> {
    let document = store.read(&workspace.id, conversation)?;
    let received = document.raw()["messages"].as_array().into_iter().flatten()
        .filter(|message| message["metadata"]["background_command_notice"] == true)
        .filter_map(|message| message["metadata"]["command_id"].as_str())
        .collect::<std::collections::HashSet<_>>();
    let timestamp = now();
    let english = crate::web_assets::personalization::english(&store.data_dir);
    Ok(notices.iter().filter(|notice| notice["command_id"].as_str().is_some_and(|id| !received.contains(id)))
        .map(|notice| notice_message(notice, timestamp, english)).collect())
}

fn notice_message(notice: &Value, timestamp: f64, english: bool) -> Value {
    let command_id = notice["command_id"].as_str().unwrap_or_default();
    let output = notice["output"].as_str().map(str::trim_end)
        .filter(|text| !text.is_empty()).unwrap_or("[no_output]");
    let header = if english { "[Background run_command finished]" } else { "[后台 run_command 完成]" };
    let mut content = format!("[系统通知|background_command]\n{header}[id={command_id}]\n{output}");
    if let Some(error) = notice["versioning_error"].as_str() {
        let warning = if english { "Could not archive command changes" } else { "命令改动存档失败" };
        content.push_str(&format!("\n{warning} ({error})"));
    }
    let id = format!("background_notice_{command_id}");
    json!({"role":"user","content":content,"message_id":id,"metadata":{
        "message_id":id,"message_source":"background_command","auto_message_type":"background_command",
        "starts_work":false,"command_id":notice["command_id"],
        "sub_agent_notice":true,"background_command_notice":true,"timestamp":iso_time(timestamp),
    }})
}

fn notice_ids(notices: &[Value]) -> Vec<String> {
    notices.iter().filter_map(|notice| notice["command_id"].as_str()).map(str::to_owned).collect()
}

fn live_owner(store: &Store, task_id: &str) -> Result<Owner, String> {
    let task = store.tasks.get(task_id).filter(|task| task.status == Status::Running && !task.cancel_requested)
        .ok_or("Task stopped")?;
    let principal = &task.approval.as_ref().ok_or("Task lacks an authenticated execution scope")?.principal;
    if principal.username() != HOST || principal.workspace_id() != task.workspace_id {
        return Err("Task process owner does not match its authenticated workspace".into());
    }
    verify_workspace_binding(store, &task.workspace_id, None).map_err(|error| error.message)?;
    Ok(Owner { user: HOST.into(), workspace_id: task.workspace_id.clone(), workspace: store.workspaces[&task.workspace_id].clone(), conversation: task.conversation_id.clone(), actor: None })
}

pub(super) fn live_scope(store: &Store, task_id: &str) -> Result<(Scope, Value), String> {
    let owner = live_owner(store, task_id)?;
    let task = &store.tasks[task_id];
    let (header, _) = store.header(&owner.workspace_id, &owner.conversation).map_err(|error| error.message)?;
    verify_conversation_root(&owner.workspace, &header).map_err(|error| error.message)?;
    let metadata = &header["metadata"];
    if !metadata.get("conversation_kind").is_none_or(|kind| kind == "agent") || metadata["git_review"].is_object() {
        return Err("The current task does not use the main Host process scope".into());
    }
    let execution_root = match &task.execution_root {
        Some(root) => crate::worktree::native_execution_directory(root).map_err(|error| error.to_string())?,
        None => owner.workspace.clone(),
    };
    if !execution_root.starts_with(&owner.workspace) {
        return Err("External worktree process authority is unavailable".into());
    }
    let (_, settings) = task_scope(store, task_id)?;
    let (permission, execution) = settings.process_modes().ok_or("Invalid task process mode")?;
    let write = permission == PermissionMode::Unrestricted;
    let approval_required = matches!(permission, PermissionMode::Approval | PermissionMode::AutoApproval);
    let network = Network::from_metadata(&metadata["network_permission"]).map_err(|error| error.to_string())?;
    let scope = Scope { owner, execution_root, access: SandboxAccess { write, network }, mode: execution, approval_required };
    Ok((scope, metadata.clone()))
}

fn request_owner(store: &Store, workspace: &RegisteredWorkspace, conversation: Option<&str>) -> Result<Option<Owner>, RuntimeError> {
    verify_workspace_binding(store, &workspace.id, Some(&workspace.path))?;
    let Some(id) = conversation.map(str::trim).filter(|id| !id.is_empty()) else { return Ok(None) };
    let (header, _) = store.header(&workspace.id, id)?;
    verify_conversation_root(&workspace.path, &header).map_err(|_| RuntimeError::session_not_found())?;
    if !header["metadata"].get("conversation_kind").is_none_or(|kind| kind == "agent") { return Ok(None); }
    Ok(Some(registered_owner(workspace, id)))
}

fn registered_owner(workspace: &RegisteredWorkspace, conversation: &str) -> Owner {
    Owner { user: HOST.into(), workspace_id: workspace.id.clone(), workspace: workspace.path.clone(), conversation: conversation.into(), actor: None }
}

/// Mount inside the existing Gateway authorization and workspace middleware.
/// This is the sole process route accepting a Host Bearer credential.
pub fn gateway_router(runtime: Runtime) -> Router {
    Router::new().route("/api/background_commands", get(background_list).options(options)).with_state(runtime)
}

/// Mount inside the authenticated Host Web router and its workspace middleware.
pub fn browser_router(runtime: Runtime) -> Router {
    Router::new()
        .route("/api/background_commands/{id}", get(background_detail).options(options))
        .route("/api/background_commands/{id}/cancel", post(background_cancel).options(options))
        .route("/api/background_commands/stop_all", post(stop_background_scope).options(options))
        .route("/api/terminals", get(terminals).options(options))
        .route("/api/terminals/{name}/output", get(terminal_output).options(options))
        .with_state(runtime)
}

/// The monitor frontend supplies an opaque execution ID, without workspace selection.
pub fn monitor_router(runtime: Runtime) -> Router {
    Router::new().route("/api/gui/monitor_snapshot", get(monitor).options(options)).with_state(runtime)
}

#[derive(Default, Deserialize)]
struct ConversationQuery {
    conversation_id: Option<String>,
    limit: Option<String>,
    lines: Option<String>,
}

async fn options() -> StatusCode { StatusCode::NO_CONTENT }

async fn background_list(
    State(runtime): State<Runtime>, Extension(workspace): Extension<RegisteredWorkspace>, Query(query): Query<ConversationQuery>,
) -> Reply {
    match runtime.fetch_remote_process_state(&workspace, query.conversation_id.as_deref(), json!({"action":"background_list","limit":numeric(query.limit.as_deref(), 200, 1000)})).await {
        Ok(Some(value)) => return response(Ok(value)),
        Err(error) => return response(Err(error)),
        Ok(None) => (),
    }
    blocking(move || {
        let store = runtime.store()?;
        let owner = list_owner(&store, &workspace, &query)?;
        Ok(store.process_resources.background_list(owner.as_ref(), numeric(query.limit.as_deref(), 200, 1000)))
    }).await
}

async fn background_detail(
    State(runtime): State<Runtime>, Extension(workspace): Extension<RegisteredWorkspace>, Query(query): Query<ConversationQuery>,
    RoutePath(id): RoutePath<String>, browser: Option<Extension<BrowserSession>>,
) -> Reply {
    if browser.is_none() { return browser_required(); }
    match runtime.fetch_remote_process_state(&workspace, query.conversation_id.as_deref(), json!({"action":"background_detail","id":id})).await {
        Ok(Some(value)) => return response(Ok(value)),
        Err(error) => return response(Err(error)),
        Ok(None) => (),
    }
    blocking(move || {
        let store = runtime.store()?;
        let owner = request_owner(&store, &workspace, query.conversation_id.as_deref())?.ok_or_else(missing_conversation)?;
        store.process_resources.background_detail(&owner, &id).map_err(io_status)
    }).await
}

async fn background_cancel(
    State(runtime): State<Runtime>, Extension(workspace): Extension<RegisteredWorkspace>, Query(query): Query<ConversationQuery>,
    RoutePath(id): RoutePath<String>, browser: Option<Extension<BrowserSession>>,
) -> Reply {
    if browser.is_none() { return browser_required(); }
    match runtime.fetch_remote_process_state(&workspace, query.conversation_id.as_deref(), json!({"action":"background_cancel","id":id})).await {
        Ok(Some(value)) => return response(Ok(value)),
        Err(error) => return response(Err(error)),
        Ok(None) => (),
    }
    let cancellation = tokio::task::spawn_blocking(move || {
        let mut store = runtime.store()?;
        let owner = request_owner(&store, &workspace, query.conversation_id.as_deref())?.ok_or_else(missing_conversation)?;
        store.process_resources.cancel_background(&owner, &id).map_err(io_status)
    }).await;
    match cancellation {
        Ok(Ok(pending)) => response(pending.finish().await.map_err(io_status)),
        Ok(Err(error)) => response(Err(error)),
        Err(_) => response(Err(interrupted())),
    }
}

async fn stop_background_scope(
    State(runtime): State<Runtime>, Extension(workspace): Extension<RegisteredWorkspace>,
    browser: Option<Extension<BrowserSession>>, Json(query): Json<ConversationQuery>,
) -> Reply {
    if browser.is_none() { return browser_required(); }
    match runtime.fetch_remote_process_state(&workspace, query.conversation_id.as_deref(), json!({"action":"background_stop"})).await {
        Ok(Some(value)) => return response(Ok(value)),
        Err(error) => return response(Err(error)),
        Ok(None) => (),
    }
    blocking(move || {
        let mut store = runtime.store()?;
        let owner = request_owner(&store, &workspace, query.conversation_id.as_deref())?
            .ok_or_else(missing_conversation)?;
        let count = store.process_resources.stop_background(&owner);
        Ok(json!({"success":true,"data":{"stopped_count":count}}))
    }).await
}

async fn terminals(
    State(runtime): State<Runtime>, Extension(workspace): Extension<RegisteredWorkspace>, Query(query): Query<ConversationQuery>,
    browser: Option<Extension<BrowserSession>>,
) -> Reply {
    if browser.is_none() { return browser_required(); }
    match runtime.fetch_remote_process_state(&workspace, query.conversation_id.as_deref(), json!({"action":"terminals"})).await {
        Ok(Some(value)) => return response(Ok(value)),
        Err(error) => return response(Err(error)),
        Ok(None) => (),
    }
    blocking(move || {
        let store = runtime.store()?;
        check_terminal_policy(&store.data_dir)?;
        let owner = list_owner(&store, &workspace, &query)?;
        Ok(store.process_resources.terminal_list(owner.as_ref()))
    }).await
}

async fn terminal_output(
    State(runtime): State<Runtime>, Extension(workspace): Extension<RegisteredWorkspace>, Query(query): Query<ConversationQuery>,
    RoutePath(name): RoutePath<String>, browser: Option<Extension<BrowserSession>>,
) -> Reply {
    if browser.is_none() { return browser_required(); }
    match runtime.fetch_remote_process_state(&workspace, query.conversation_id.as_deref(), json!({"action":"terminal_output","id":name,"lines":numeric(query.lines.as_deref(), 100, 2000)})).await {
        Ok(Some(value)) => return response(Ok(value)),
        Err(error) => return response(Err(error)),
        Ok(None) => (),
    }
    blocking(move || {
        let store = runtime.store()?;
        check_terminal_policy(&store.data_dir)?;
        let owner = request_owner(&store, &workspace, query.conversation_id.as_deref())?.ok_or_else(missing_conversation)?;
        store.process_resources.terminal_output(&owner, &name, numeric(query.lines.as_deref(), 100, 2000)).map_err(io_status)
    }).await
}

#[derive(Deserialize)]
struct MonitorQuery {
    #[serde(rename = "executionId")]
    display_id: Option<String>,
    execution_id: Option<String>,
    id: Option<String>,
    stage: Option<String>,
}

async fn monitor(
    State(runtime): State<Runtime>, Query(query): Query<MonitorQuery>, browser: Option<Extension<BrowserSession>>,
) -> Reply {
    if browser.is_none() { return browser_required(); }
    blocking(move || {
        let id = [query.display_id, query.execution_id, query.id].into_iter().flatten().find(|id| !id.is_empty())
            .ok_or_else(|| RuntimeError::bad_request("Missing execution ID"))?;
        let stage = if query.stage.is_some_and(|value| value.eq_ignore_ascii_case("after")) { MonitorStage::After } else { MonitorStage::Before };
        let store = runtime.store()?;
        let missing = || RuntimeError::new(404, "Monitor snapshot not found");
        let (owner, snapshot) = store.process_resources.monitor(HOST, &id, stage).ok_or_else(missing)?;
        verify_workspace_binding(&store, &owner.workspace_id, Some(&owner.workspace)).map_err(|_| missing())?;
        let (header, _) = store.header(&owner.workspace_id, &owner.conversation).map_err(|_| missing())?;
        verify_conversation_root(&owner.workspace, &header).map_err(|_| missing())?;
        Ok(json!({"success":true,"snapshot":snapshot,"stage":stage.text()}))
    }).await
}

impl Runtime {
    pub(crate) fn command_terminals(&self, workspace: &RegisteredWorkspace, conversation: Option<&str>) -> Result<Value, RuntimeError> {
        let store = self.store()?;
        let owner = if conversation.is_some() && terminal_allowed(&store.data_dir).map_err(RuntimeError::storage)? {
            request_owner(&store,workspace,conversation)?
        } else { None };
        Ok(store.process_resources.terminal_list(owner.as_ref()))
    }
}

fn check_terminal_policy(data: &Path) -> Result<(), RuntimeError> {
    if terminal_allowed(data).map_err(RuntimeError::storage)? { Ok(()) }
    else { Err(RuntimeError::new(403, "Realtime terminal has been disabled by the administrator")) }
}

fn list_owner(store: &Store, workspace: &RegisteredWorkspace, query: &ConversationQuery) -> Result<Option<Owner>, RuntimeError> {
    match request_owner(store, workspace, query.conversation_id.as_deref()) {
        Err(error) if matches!(error.status, 400 | 404) => Ok(None),
        result => result,
    }
}

fn missing_conversation() -> RuntimeError { RuntimeError::new(404, "Conversation not found") }
fn interrupted() -> RuntimeError { RuntimeError::new(500, "Process resource operation interrupted") }
fn numeric(value: Option<&str>, default: usize, maximum: i64) -> usize {
    value.and_then(|value| value.trim().parse::<i64>().ok()).map_or(default, |number| number.clamp(1, maximum) as usize)
}

fn io_status(error: io::Error) -> RuntimeError {
    let status = match error.kind() {
        io::ErrorKind::NotFound => 404,
        io::ErrorKind::PermissionDenied => 403,
        _ => 503,
    };
    RuntimeError::new(status, error.to_string())
}

fn failure(error: impl Into<String>) -> Value { json!({"success":false,"status":"error","error":error.into()}) }
fn browser_required() -> Reply { response(Err(RuntimeError::new(401, "Browser session required"))) }

fn response(result: Result<Value, RuntimeError>) -> Reply {
    let (status, value) = match result {
        Ok(value) => (StatusCode::OK, value),
        Err(error) => (StatusCode::from_u16(error.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), json!({"success":false,"error":error.message})),
    };
    (status, [(CACHE_CONTROL, "private, no-store")], Json(value))
}

async fn blocking(run: impl FnOnce() -> Result<Value, RuntimeError> + Send + 'static) -> Reply {
    response(tokio::task::spawn_blocking(run).await.unwrap_or_else(|_| Err(interrupted())))
}

#[cfg(test)]
#[path = "../../../test/2026-11-26_Rust运行资源/process_resources.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../test/2026-11-27_Rust后台完成通知/notice_message.rs"]
mod notice_message_tests;
