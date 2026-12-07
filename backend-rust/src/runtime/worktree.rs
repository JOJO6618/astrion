use std::{path::{Path, PathBuf}, sync::MutexGuard};

use serde_json::{Value, json};

use crate::{sub_agents::Parent, workspace_catalog::RegisteredWorkspace, worktree::{Target, Worktree}};

use super::{
    LegacyDocument, Runtime, RuntimeError, approval::task_scope, legacy_error, writable_task,
    store::{Status, Store, validate_workspace},
};

pub(super) use crate::worktree::tools::{ENTER, supports};
use crate::worktree::tools::definitions;

pub(super) fn schemas(metadata: &Value) -> Vec<Value> {
    if metadata["git_worktree_enabled"] == true {
        Vec::from(definitions(false))
    } else {
        Vec::new()
    }
}

impl Runtime {
    pub(super) fn worktree_tools(&self, task_id: &str) -> Result<Vec<Value>, String> {
        let store = self.store().map_err(|error| error.message)?;
        let task = store.tasks.get(task_id).ok_or("Task is not available")?;
        let (header, _) = store.header(&task.workspace_id, &task.conversation_id).map_err(|error| error.message)?;
        Ok(schemas(&header["metadata"]))
    }

    pub(super) async fn switch_remote_worktree(
        &self, task: &str, binding: &astrion_remote_device::session::Binding, call: &str,
        name: &str, args: &Value, batch: &[Value],
    ) -> Value {
        let run = async {
            if self.worktree_tools(task)?.is_empty() || !self.can_edit_settings(task)? {
                return Err("当前对话不允许切换远程工作树。".into());
            }
            if name == ENTER {
                let _: Target = serde_json::from_value(args["target"].clone()).map_err(|e| e.to_string())?;
            }
            let arguments = args.as_object().cloned().ok_or("无效的工作树参数。")?;
            let request = crate::approval::ToolRequest {
                tool_call_id: call.into(), tool_name: name.into(), arguments,
                preview: json!({"target":args["target"],"remote_source":{
                    "device":binding.target.device_name,"workspace":binding.target.name,"binding":binding.id,
                }}).as_object().unwrap().clone(),
                approval_type: crate::approval::ApprovalType::SandboxWrite,
                browser_site: None,
            };
            if let Err(denied) = self.approve_mutation_request(task, &request, batch).await {
                return Ok(denied);
            }
            let result = self.send_approved_remote_change(task, binding, &format!("{task}/{call}"),
                name, args, astrion_remote_device::edit_authorization::FileVersion::Missing).await?;
            if result["success"] != true { return Ok(result); }
            let worktree = serde_json::from_value(result["worktree"].clone()).map_err(|e| e.to_string())?;
            let (workspace, root, conversation) = self.remote_location(task)?;
            self.remote_host.as_ref().ok_or("远程 Host 不可用。")?
                .select_worktree(&workspace, &root, &conversation, binding, worktree).map_err(|e| e.to_string())?;
            Ok(result)
        };
        run.await.unwrap_or_else(|error: String| json!({"success":false,"error":error}))
    }

    pub(super) async fn execute_worktree_tool(
        &self, task_id: &str, name: &str, args: &Value,
    ) -> Result<(Value, Option<crate::tools::ToolSet>), String> {
        let target = if name == ENTER {
            match serde_json::from_value::<Target>(args["target"].clone()) {
                Ok(value) => Some(value),
                Err(error) => return Ok((json!({"success":false,"error":format!("无效工作树目标：{error}")}),None)),
            }
        } else {
            None
        };
        let runtime = self.clone();
        let task_id = task_id.to_owned();
        let result = tokio::task::spawn_blocking(move || runtime.switch_task_worktree(&task_id, target))
            .await.map_err(|error| error.to_string())?;
        Ok(result.unwrap_or_else(|error| (json!({"success":false,"error":error.message}),None)))
    }

    fn switch_task_worktree(&self, task_id: &str, target: Option<Target>)
        -> Result<(Value, Option<crate::tools::ToolSet>), RuntimeError>
    {
        let mut store = self.store()?;
        let task = writable_task(&mut store, task_id).map_err(RuntimeError::bad_request)?;
        let (workspace_id, conversation) = (task.workspace_id.clone(), task.conversation_id.clone());
        let root = registered_root(&store, &workspace_id)?.to_path_buf();
        let (_, settings) = task_scope(&store, task_id).map_err(RuntimeError::bad_request)?;
        let Some((permission, execution)) = settings.process_modes() else {
            return Err(RuntimeError::bad_request("工作树权限无效。"));
        };
        if permission == crate::approval::PermissionMode::ReadOnly {
            return Err(RuntimeError::bad_request("只读或计划模式不能切换工作树。"));
        }
        let doc = store.read(&workspace_id, &conversation)?;
        let mut raw = doc.into_raw();
        let meta = &mut raw["metadata"];
        if meta["git_worktree_enabled"] != true {
            return Err(RuntimeError::bad_request("当前对话未启用 Git worktree。"));
        }
        let worktree = Worktree::new(&root).map_err(invalid)?;
        let mut binding = match target {
            Some(target) => {
                let source = worktree.execution_root(meta).map_err(invalid)?;
                worktree.prepare(target, &source, "execute", "approval").map_err(invalid)?
            }
            None => {
                if let Some(source) = departing_tree(meta) {
                    self.require_idle_worktree(&store, &workspace_id, &conversation, &root, source)?;
                }
                worktree.main_binding().map_err(invalid)?
            }
        };
        if !super::host_policy::scheduled_worktree_authorized(&store, &root, &binding.directory,
            execution == crate::approval::ExecutionMode::Direct)?
        {
            return Err(RuntimeError::bad_request("工作树目录不在当前路径授权范围内。"));
        }
        if binding.active { self.require_free_worktree(&binding.directory)?; }
        let saved = &meta["git_worktree"];
        if saved["directory"] == json!(binding.directory) && saved["branch"] == binding.branch {
            return Ok((json!({"success":true,"state":saved}), None));
        }
        let execution_root = binding.active.then(|| binding.directory.clone());
        let base = store.workspace_tools.get(&workspace_id).unwrap_or(&self.tools);
        let tools = if let Some(directory) = &execution_root {
            base.with_execution_root(directory, &store.data_dir).map_err(RuntimeError::storage)?
        } else {
            base.clone()
        };
        binding.revision = saved["revision"].as_u64().unwrap_or_default().checked_add(1)
            .ok_or_else(|| RuntimeError::storage("工作树切换版本号超出上限。"))?;
        let state = json!(binding);
        meta["git_worktree"] = state.clone();
        // Keep a recovery notice if the run stops before committing the tool receipt.
        meta["git_worktree_notice"] = state.clone();
        let document = LegacyDocument::from_value(raw).map_err(legacy_error)?;
        store.persist(&workspace_id, document, false)?;
        store.tasks.get_mut(task_id).ok_or_else(RuntimeError::task_not_found)?.execution_root = execution_root;
        Ok((json!({"success":true,"state":state,"message":"当前执行目录已切换。"}), Some(tools)))
    }

    pub(crate) async fn remote_worktree_view(&self, workspace: &RegisteredWorkspace, conversation: &str) -> Result<Option<Value>, RuntimeError> {
        let Some(host) = &self.remote_host else { return Ok(None); };
        let Some(binding) = host.binding(&workspace.id, conversation).map_err(RuntimeError::storage)? else { return Ok(None); };
        if self.web_metadata(&workspace.id, conversation)?["git_worktree_enabled"] != true {
            return Ok(Some(json!({"success":true,"data":{"enabled":false,"remote":true}})));
        }
        let request = json!({"operation":"worktree_view","binding_id":binding.id});
        let reply = host.request_bound(&workspace.id, &workspace.path, conversation, &binding, &request).await.map_err(invalid)?;
        if reply["success"] != true {
            return Err(invalid(reply["error"].as_str().unwrap_or("目标工作树不可用。")));
        }
        Ok(Some(reply))
    }

    pub(crate) async fn change_remote_worktree(
        &self, workspace: &RegisteredWorkspace, conversation: &str, target: &Option<Target>, expected_binding: Option<&str>,
    ) -> Result<Option<Value>, RuntimeError> {
        let binding = self.remote_host.as_ref().map(|host| host.binding(&workspace.id, conversation))
            .transpose().map_err(RuntimeError::storage)?.flatten();
        if binding.as_ref().map(|binding| binding.id.as_str()) != expected_binding {
            return Err(RuntimeError::new(409, "远程连接已变更，请重新打开工作树列表。"));
        }
        let (Some(host), Some(binding)) = (&self.remote_host, binding) else { return Ok(None); };
        let check_idle = |store: &Store| -> Result<(), RuntimeError> {
            if store.tasks.values().any(|task| task.workspace_id == workspace.id
                && task.conversation_id == conversation && task.status == Status::Running) {
                return Err(RuntimeError::new(409, "主智能体运行中，不能切换工作树。"));
            }
            Ok(())
        };
        {
            let store = self.store()?;
            check_idle(&store)?;
            let (document, _) = store.header(&workspace.id, conversation)?;
            let meta = &document["metadata"];
            if meta["git_worktree_enabled"] != true {
                return Err(invalid("当前对话未启用 Git worktree。"));
            }
            if matches!(target, Some(Target::Create { .. })) && (meta["work_mode"] == "plan"
                || !matches!(meta["permission_mode"].as_str(), Some("approval" | "auto_approval" | "unrestricted")))
            {
                return Err(invalid("只读或计划模式不能创建工作树。"));
            }
        }
        let operation = if target.is_some() { ENTER } else { "exit_worktree" };
        let id = format!("manual-worktree/{}/{}", conversation, uuid::Uuid::new_v4());
        let result = self.send_signed_remote_operation(&workspace.id, &workspace.path, conversation, &binding,
            &id, operation, &json!({"target":target}), astrion_remote_device::edit_authorization::FileVersion::Missing)
            .await.map_err(invalid)?;
        if result["success"] != true {
            return Err(invalid(result["error"].as_str().unwrap_or("目标工作树切换失败。")));
        }
        let worktree = serde_json::from_value(result["worktree"].clone()).map_err(invalid)?;
        let store = self.store()?;
        check_idle(&store)?;
        host.select_worktree(&workspace.id, &workspace.path, conversation, &binding, worktree).map_err(invalid)?;
        Ok(Some(result))
    }

    pub fn worktree_view(
        &self,
        workspace_id: &str,
        conversation_id: Option<&str>,
        enabled_default: bool,
    ) -> Result<Value, RuntimeError> {
        if let Some(id) = conversation_id
            && let Some(host) = &self.remote_host
            && host.binding(workspace_id, id).map_err(RuntimeError::storage)?.is_some()
        {
            return Ok(json!({"enabled":false,"remote":true}));
        }
        let store = self.store()?;
        let root = registered_root(&store, workspace_id)?;
        let metadata = match conversation_id {
            Some(id) => store.read(workspace_id, id)?.raw()["metadata"].clone(),
            None => json!({"git_worktree_enabled":enabled_default}),
        };
        if metadata["git_worktree_enabled"] != true {
            return Ok(json!({"enabled":false}));
        }
        Worktree::new(root)
            .and_then(|service| service.view(&metadata))
            .map_err(invalid)
    }

    pub fn inspect_worktree(
        &self,
        workspace_id: &str,
        directory: &Path,
    ) -> Result<Value, RuntimeError> {
        let root = self
            .bound_workspace(workspace_id)?
            .ok_or_else(|| RuntimeError::bad_request("Workspace is not bound"))?;
        Ok(
            match Worktree::new(&root).and_then(|worktree| worktree.inspect(directory)) {
                Ok(binding) => {
                    let inside = binding.directory.starts_with(crate::project_git::path_for_git(&root));
                    json!({"valid":true,"directory":binding.directory,"branch":binding.branch,"head":binding.head,
                        "inside_workspace":inside})
                }
                Err(error) => json!({"valid":false,"error":error.to_string()}),
            },
        )
    }

    pub fn change_worktree(
        &self,
        workspace_id: &str,
        conversation_id: &str,
        target: Option<Target>,
    ) -> Result<Value, RuntimeError> {
        if let Some(host) = &self.remote_host
            && host.binding(workspace_id, conversation_id).map_err(RuntimeError::storage)?.is_some()
        {
            return Err(RuntimeError::new(409, "当前对话连接了远程工作区。请先断开连接，再切换本机工作树。"));
        }
        let store = self.store()?;
        let root = registered_root(&store, workspace_id)?;
        if store.tasks.values().any(|task| {
            task.workspace_id == workspace_id
                && task.conversation_id == conversation_id
                && task.status == Status::Running
        }) {
            return Err(RuntimeError::new(409, "主智能体运行中，不能切换工作树。"));
        }
        let doc = store.read(workspace_id, conversation_id)?;
        let mut raw = doc.into_raw();
        let meta = &mut raw["metadata"];
        if meta["git_worktree_enabled"] != true {
            return Err(RuntimeError::bad_request("当前对话未启用 Git worktree。"));
        }
        let worktree = Worktree::new(root).map_err(invalid)?;
        let mut binding = match target {
            Some(target) => {
                let source = if matches!(target, Target::Create { .. }) {
                    worktree.execution_root(meta).map_err(invalid)?
                } else {
                    root.to_path_buf()
                };
                worktree
                    .prepare(
                        target,
                        &source,
                        meta["work_mode"].as_str().unwrap_or("plan"),
                        meta["permission_mode"].as_str().unwrap_or("readonly"),
                    )
                    .map_err(invalid)?
            }
            None => {
                if let Some(source) = departing_tree(meta) {
                    self.require_idle_worktree(&store, workspace_id, conversation_id, root, source)?;
                }
                worktree.main_binding().map_err(invalid)?
            }
        };
        if binding.active { self.require_free_worktree(&binding.directory)?; }
        let saved = &meta["git_worktree"];
        if saved["directory"] == json!(binding.directory) && saved["branch"] == binding.branch {
            return Ok(json!({"success":true,"state":saved,"warnings":[]}));
        }
        let revision = saved["revision"].as_u64().unwrap_or(0);
        binding.revision = revision
            .checked_add(1)
            .ok_or_else(|| RuntimeError::storage("工作树切换版本号超出上限。"))?;
        let state = json!(binding);
        meta["git_worktree"] = state.clone();
        if meta["frozen_system_prompt"]
            .as_str()
            .is_some_and(|prompt| !prompt.is_empty())
        {
            meta["git_worktree_notice"] = state.clone();
        }
        let doc = LegacyDocument::from_value(raw).map_err(legacy_error)?;
        store
            .persist(workspace_id, doc, false)
            .map_err(|mut error| {
                if binding.active {
                    error.message.push_str(&format!(
                        "\n已保留分支 {}，目录 {}。",
                        binding.branch,
                        binding.directory.display()
                    ));
                }
                error
            })?;
        Ok(
            json!({"success":true,"state":state,"warnings":[],"message":"执行目录已切换；工作树和修改已保留。"}),
        )
    }

    fn require_idle_worktree(
        &self, store: &Store, workspace_id: &str, conversation: &str, workspace: &Path, source: &Path,
    ) -> Result<(), RuntimeError> {
        if workspace == source { return Ok(()); }
        let mut reasons = Vec::new();
        if let Some(children) = &self.sub_agents {
            let bound = RegisteredWorkspace { id: workspace_id.into(), path: workspace.to_owned(), label: String::new() };
            if children.follows_running_worktree(&bound, conversation, source).map_err(RuntimeError::storage)? {
                reasons.push("还有子智能体在运行".to_owned());
            }
        }
        let (background, terminal) = store.process_resources.worktree_busy(workspace_id, workspace, conversation, source);
        if background {
            reasons.push("还有后台命令在运行".to_owned());
        }
        if let Some(terminal) = terminal {
            reasons.push(format!("终端 {terminal} 仍在当前执行目录运行"));
        }
        if reasons.is_empty() { return Ok(()); }
        Err(RuntimeError::new(409, format!(
            "当前执行目录仍有进行中的工作，暂不能退出：{}。", reasons.join("；")
        )))
    }

    pub(super) fn require_free_worktree(&self, directory: &Path) -> Result<(), RuntimeError> {
        if let Some(children) = &self.sub_agents
            && children.occupies_worktree(directory).map_err(RuntimeError::storage)?
        {
            return Err(RuntimeError::new(409, "目标工作树已被独立子智能体占用。"));
        }
        Ok(())
    }

    pub(crate) fn with_child_worktree_change<T>(
        &self, parent: &Parent, change: impl FnOnce(&ChildWorktreeGate<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        let store = self.store().map_err(|error| error.message)?;
        super::verify_workspace_binding(&store, &parent.workspace_id, Some(&parent.root)).map_err(|error| error.message)?;
        change(&ChildWorktreeGate { store })
    }

    pub(crate) fn authorize_child_external_file(
        &self, workspace_id: &str, workspace: &Path, path: &Path, direct: bool,
    ) -> Result<(), String> {
        let store = self.store().map_err(|error| error.message)?;
        super::verify_workspace_binding(&store, workspace_id, Some(workspace)).map_err(|error| error.message)?;
        authorize_child(&store, workspace, path, direct)
    }

    /// The runtime workspace remains the identity for storage and knowledge.
    /// Only the task's filesystem capability and approval scope move.
    pub(super) fn worktree_execution_root(
        store: &Store,
        workspace_id: &str,
        metadata: &Value,
    ) -> Result<Option<PathBuf>, RuntimeError> {
        if metadata["git_worktree_enabled"] != true || metadata["git_worktree"].is_null() {
            return Ok(None);
        }
        let root = registered_root(store, workspace_id)?;
        let actual = Worktree::new(root)
            .and_then(|worktree| worktree.execution_root(metadata))
            .map_err(invalid)?;
        Ok((actual != crate::project_git::path_for_git(root).as_ref()).then_some(actual))
    }
}

pub(crate) struct ChildWorktreeGate<'a> {
    store: MutexGuard<'a, Store>,
}

impl ChildWorktreeGate<'_> {
    pub(crate) fn authorize(&self, workspace: &Path, directory: &Path, direct: bool) -> Result<(), String> {
        authorize_child(&self.store, workspace, directory, direct)
    }

    pub(crate) fn require_unoccupied(&self, directory: &Path, actor: &str) -> Result<(), String> {
        if self.store.workspaces.values().any(|root| crate::project_git::path_for_git(root).as_ref() == directory)
            || self.store.tasks.values().any(|task| task.status == Status::Running
                && task.execution_root.as_deref() == Some(directory))
        {
            return Err("目标工作树正在作为主智能体的执行目录。".into());
        }
        for workspace_id in self.store.workspaces.keys() {
            let path = self.store.workspace_dir(workspace_id).map_err(|error| error.message)?;
            if path.join(crate::conversation_db::FILENAME).is_file()
                && crate::conversation_db::Database::open(&path)?.has_worktree_binding(&directory.to_string_lossy())?
            {
                return Err("目标工作树已被主对话绑定。".into());
            }
        }
        if self.store.process_resources.worktree_busy_for_other_actor(directory, actor) {
            return Err("目标工作树还有活动进程。".into());
        }
        Ok(())
    }

    pub(crate) fn require_actor_idle(&self, actor: &str, directory: &Path) -> Result<(), String> {
        if self.store.process_resources.child_worktree_busy(directory, actor) {
            return Err(format!("子智能体当前目录 {} 仍有活动终端，请先关闭终端。", directory.display()));
        }
        Ok(())
    }
}

pub(super) fn authorize_child(store: &Store, workspace: &Path, directory: &Path, direct: bool) -> Result<(), String> {
    if super::host_policy::scheduled_worktree_authorized(store, workspace, directory, direct).map_err(|error| error.message)? {
        Ok(())
    } else {
        Err("目标工作树不在子智能体当前可读写路径授权范围内。".into())
    }
}

// Compare process roots with the saved path only; do not open or re-authorize
// that path. Exiting also recovers a binding whose tree was removed externally.
fn departing_tree(metadata: &Value) -> Option<&Path> {
    let state = &metadata["git_worktree"];
    (state["active"] == true).then(|| state["directory"].as_str().map(Path::new))?
        .filter(|path| path.is_absolute())
}

pub(super) fn complete_notice(raw: &Value, batch: &[Value]) -> bool {
    let Some(revision) = raw["metadata"]["git_worktree_notice"]["revision"].as_u64() else { return false; };
    let Some(calls) = batch.first().and_then(|message| message["tool_calls"].as_array()) else { return false; };
    batch.iter().skip(1).any(|row| row["role"] == "tool"
        && calls.iter().any(|call| call["id"] == row["tool_call_id"]
            && (call["function"]["name"].as_str().is_some_and(supports)
                || (call["function"]["name"] == super::tool_loading::CALL && row["name"].as_str().is_some_and(supports))))
        && row["content"].as_str().and_then(|value| serde_json::from_str::<Value>(value).ok())
            .is_some_and(|result| result["success"] == true && result["state"]["revision"].as_u64() == Some(revision)))
}

pub(super) fn notice(metadata: &mut Value) -> Option<Value> {
    let pending = metadata.as_object_mut()?.remove("git_worktree_notice")?;
    let directory = pending["directory"].as_str()?;
    let branch = pending["branch"].as_str().unwrap_or_default();
    let revision = pending["revision"].as_u64()?;
    Some(
        json!({"role":"user","content":format!("用户已切换当前对话的 Git 工作树。执行目录：{directory}。当前分支：{branch}。后续文件操作与命令以该目录为基准。"),
        "metadata":{"message_source":"git_worktree_change","worktree_revision":revision,"starts_work":false}}),
    )
}

fn registered_root<'a>(store: &'a Store, workspace_id: &str) -> Result<&'a Path, RuntimeError> {
    validate_workspace(workspace_id)?;
    store
        .workspaces
        .get(workspace_id)
        .map(PathBuf::as_path)
        .ok_or_else(|| RuntimeError::bad_request("Workspace is not bound"))
}

fn invalid(error: impl ToString) -> RuntimeError {
    RuntimeError::bad_request(error.to_string())
}
