use std::{io, path::{Component, Path, PathBuf}, sync::Arc};

use cap_fs_ext::{DirExt, MetadataExt};
use cap_std::fs::Dir;
use serde_json::{Value, json};

use crate::{
    approval::{ApprovalPrincipal, ApprovalType, ExecutionMode, TaskScope, ToolRequest, exempt_workspace_write},
    knowledge::storage::open_canonical_dir,
    process_runtime::{Network, Owner, SandboxAccess, Scope},
    project_git::path_for_git,
    runtime::{Runtime, versioning::ActorCapture},
    web_assets::personalization::modify_history_enabled,
    tools::{read_file::ReadFile, write_file::WorkspaceFileWriter},
};

use super::{Record, same_path, string};

const INVALID_SCOPE: &str = "子智能体的原工作区、工作目录或固定权限不可用。";

fn mkdir(parent: &Dir, path: impl AsRef<Path>) -> io::Result<Dir> {
    let path = path.as_ref();
    match parent.create_dir(path) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
        Err(error) => return Err(error),
    }
    parent.open_dir_nofollow(path)
}

#[derive(Clone, Copy)]
pub(crate) struct ParentAccess {
    pub limited: bool,
    pub direct: bool,
    pub unrestricted: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Access {
    ReadOnly,
    WorkDir,
    Workspace,
    Sandbox,
    Full,
}

impl Access {
    pub(super) fn parse(raw: &Value) -> Result<Self, String> {
        match raw.as_str() {
            Some("workspace_readonly") => Ok(Self::ReadOnly),
            Some("working_dir_write") => Ok(Self::WorkDir),
            Some("workspace_write") => Ok(Self::Workspace),
            Some("sandbox_write") => Ok(Self::Sandbox),
            Some("full_access") => Ok(Self::Full),
            _ => Err("创建子智能体必须明确选择 access_level。".into()),
        }
    }

    pub(super) fn supports_worktree(self) -> bool {
        matches!(self, Self::Workspace | Self::Sandbox | Self::Full)
    }

    pub(super) fn check_parent(self, parent: ParentAccess) -> Result<(), String> {
        let allowed = match self {
            Self::ReadOnly | Self::WorkDir | Self::Workspace => true,
            Self::Sandbox => !parent.limited,
            Self::Full => !parent.limited && parent.direct && parent.unrestricted,
        };
        allowed.then_some(()).ok_or_else(|| "子智能体所选权限超过当前允许创建的权限范围。".into())
    }
}

pub(super) fn working_directory(root: &Path, execution: Option<&Path>, requested: &Value, number: u64) -> io::Result<PathBuf> {
    if let Some(requested) = requested.as_str().filter(|value| !value.is_empty()) {
        let requested = Path::new(requested);
        if requested.components().any(|part| matches!(part, Component::ParentDir)) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, INVALID_SCOPE));
        }
        let path = execution.unwrap_or(root).join(requested);
        let contents = path.strip_prefix(root).map_err(io::Error::other)?;
        if contents.components().any(|part| !matches!(part, Component::Normal(_))) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, INVALID_SCOPE));
        }
        let mut dir = open_canonical_dir(root)?;
        for part in contents {
            dir = mkdir(&dir, &part)?;
        }
        return Ok(path);
    }
    if !requested.is_null() && !requested.is_string() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "working_dir 必须为目录路径。"));
    }
    let base = root.join(".astrion/sub_agent_work");
    let anchor = open_canonical_dir(root)?;
    let directory = mkdir(&mkdir(&anchor, &".astrion")?, &"sub_agent_work")?;
    for suffix in 1.. {
        let name = if suffix == 1 { format!("agent_{number}") } else { format!("agent_{number}_{suffix}") };
        match directory.create_dir(&name) {
            Ok(()) => return Ok(base.join(name)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

fn directory_identity(path: &Path) -> io::Result<Value> {
    let metadata = open_canonical_dir(path)?.dir_metadata()?;
    Ok(json!([metadata.dev(), metadata.ino()]))
}

pub(super) fn identity(workspace: &Path, working: &Path, execution: &Path) -> io::Result<Value> {
    Ok(json!({"workspace":directory_identity(workspace)?,"working":directory_identity(working)?,"execution":directory_identity(execution)?}))
}

pub(super) struct ChildScope {
    remote: Option<crate::runtime::remote_child::RemoteChild>,
    workspace: PathBuf,
    working: PathBuf,
    execution: PathBuf,
    writer_root: PathBuf,
    identity: Value,
    reader: ReadFile,
    external: Option<(ReadFile, WorkspaceFileWriter, TaskScope)>,
    writer: WorkspaceFileWriter,
    task: TaskScope,
    access: Access,
    can_switch_worktree: bool,
    assistant:bool,
}

impl ChildScope {
    pub(super) fn bind(record: &Record, workspace_id: &str, bound: &Path, data: &Path) -> Result<Self, String> {
        let workspace = PathBuf::from(string(record, "workspace_root").ok_or(INVALID_SCOPE)?);
        let working = PathBuf::from(string(record, "working_dir").ok_or(INVALID_SCOPE)?);
        let recorded_execution = string(record, "execution_root").map_or(working.as_path(), Path::new);
        let execution = recorded_execution.canonicalize().map_err(|_| INVALID_SCOPE)?;
        let access = Access::parse(record.get("access_level").unwrap_or(&Value::Null))?;
        let external = !execution.starts_with(bound);
        let worktree = record.get("rust_worktree");
        if !same_path(&workspace, bound) || !working.starts_with(bound)
            || external && (!access.supports_worktree()
                || worktree.is_none_or(|tree| tree["root"]["directory"] != json!(recorded_execution)))
            || !same_path(recorded_execution, &execution)
            || recorded_execution.components().any(|part| matches!(part, Component::CurDir | Component::ParentDir))
            || [&workspace, &working].into_iter().any(|path| {
                path.components().any(|part| matches!(part, Component::CurDir | Component::ParentDir))
                    || !path.canonicalize().is_ok_and(|resolved| same_path(path, &resolved))
            })
        {
            return Err(INVALID_SCOPE.into());
        }
        if let Some(state) = worktree {
            super::worktree::validate_scope(&workspace, recorded_execution, state)?;
        }
        let current = identity(&workspace, &working, &execution).map_err(|_| INVALID_SCOPE)?;
        if record.get("rust_scope_identity").is_some_and(|saved| saved != &current) {
            return Err(INVALID_SCOPE.into());
        }
        // The native text writer carries only workspace-root capabilities.
        let writer_root = if matches!(access, Access::WorkDir) { working.clone() } else { workspace.clone() };
        let reader = ReadFile::open(&workspace, data).map_err(|_| INVALID_SCOPE)?;
        let writer = WorkspaceFileWriter::new(Arc::new(ReadFile::open(&writer_root, data).map_err(|_| INVALID_SCOPE)?));
        let task_id = string(record, "task_id").ok_or(INVALID_SCOPE)?;
        let principal = ApprovalPrincipal::new(string(record, "rust_owner").unwrap_or("host"), workspace_id)
            .map_err(|error| error.to_string())?;
        let task = TaskScope::new(principal, string(record, "conversation_id").ok_or(INVALID_SCOPE)?,
            task_id, task_id, writer_root.clone(), ExecutionMode::Sandbox).map_err(|error| error.to_string())?;
        let external = if external {
            let reader = ReadFile::open(&execution, data).map_err(|_| INVALID_SCOPE)?;
            let writer = WorkspaceFileWriter::new(Arc::new(ReadFile::open(&execution, data).map_err(|_| INVALID_SCOPE)?));
            let task = TaskScope::new(task.principal().clone(), task.conversation_id(), task_id, task_id,
                execution.clone(), ExecutionMode::Sandbox).map_err(|error| error.to_string())?;
            Some((reader, writer, task))
        } else { None };
        let can_switch_worktree = access.supports_worktree() && worktree.is_some_and(|state| state["can_switch"] == true);
        let remote = record.get("rust_remote").cloned().map(serde_json::from_value).transpose().map_err(|error| error.to_string())?;
        Ok(Self { remote, workspace, working, execution, writer_root, identity: current, reader, external, writer, task, access, can_switch_worktree, assistant:record.get("asta_owner")==Some(&Value::Bool(true)) })
    }

    pub(super) fn check(&self) -> Result<(), String> {
        match identity(&self.workspace, &self.working, &self.execution) {
            Ok(current) if current == self.identity => Ok(()),
            _ => Err(INVALID_SCOPE.into()),
        }
    }

    pub(super) fn remote(&self) -> Option<&crate::runtime::remote_child::RemoteChild> { self.remote.as_ref() }

    pub(super) fn working_dir(&self) -> &Path { &self.working }

    pub(super) fn execution_root(&self) -> &Path { &self.execution }

    pub(super) fn external_worktree(&self) -> bool { self.external.is_some() }

    pub(super) fn can_switch_worktree(&self) -> bool { self.can_switch_worktree }

    pub(super) fn media_root(&self,runtime:&Runtime,path:&str)->Result<PathBuf,String>{
        if Path::new(path).starts_with(&self.execution){return Ok(self.execution.clone());}
        if self.assistant{return runtime.assistant_child_file_root(self.task.principal().workspace_id(),&self.workspace,Path::new(path),false);}
        Ok(self.workspace.clone())
    }

    pub(super) fn can_write(&self)->bool{!matches!(self.access,Access::ReadOnly)}

    pub(super) fn process_mode(&self) -> ExecutionMode {
        match self.access {
            Access::Full => ExecutionMode::Direct,
            _ => ExecutionMode::Sandbox,
        }
    }

    pub(super) fn process_scope(&self, actor: &str) -> Result<(Scope, Option<PathBuf>), String> {
        self.check()?;
        let principal = self.task.principal();
        let fixed_write_root = match self.access {
            Access::WorkDir => Some(self.working.clone()),
            Access::Workspace if !self.assistant => Some(self.workspace.clone()),
            Access::Workspace => None,
            Access::ReadOnly | Access::Sandbox | Access::Full => None,
        };
        let scope = Scope {
            owner: Owner { user: principal.username().into(), workspace_id: principal.workspace_id().into(),
                workspace: self.workspace.clone(), conversation: self.task.conversation_id().into(), actor: Some(actor.into()) },
            execution_root: self.execution.clone(),
            access: SandboxAccess { write: !matches!(self.access,Access::ReadOnly), network: Network::Restricted },
            mode: self.process_mode(), approval_required: false,
        };
        Ok((scope, fixed_write_root))
    }

    pub(super) fn file_path(&self, runtime: &Runtime, raw: &Value) -> Result<String, String> {
        self.check()?;
        let raw = raw.as_str().map(str::trim).filter(|path| !path.is_empty()).ok_or("缺少文件路径参数。")?;
        let path = Path::new(raw);
        if path.components().any(|part| matches!(part, Component::ParentDir)) {
            return Err("不允许使用上级目录路径。".into());
        }
        let path = if let Ok(relative) = path_for_git(path).strip_prefix(path_for_git(&self.workspace)) {
            self.workspace.join(relative)
        } else if let Some(path) = raw.strip_prefix("/workspace/") {
            self.workspace.join(path)
        } else if let Ok(relative) = path_for_git(path).strip_prefix(path_for_git(&self.execution)) {
            self.execution.join(relative)
        } else {
            self.execution.join(path)
        };
        runtime.check_host_data_path(self.process_mode(), &path)?;
        if self.external_worktree() && path.starts_with(&self.execution) {
            runtime.authorize_child_external_file(self.task.principal().workspace_id(), &self.workspace,
                &path, self.process_mode() == ExecutionMode::Direct)?;
        }
        Ok(path.to_string_lossy().into_owned())
    }

    pub(super) fn read(&self, runtime: &crate::runtime::Runtime, mut args: Value) -> Result<Value, String> {
        self.check()?;
        if let Some(result) = runtime.read_child_project_memory(self.task.principal().workspace_id(), &self.workspace, &args) {
            return Ok(result);
        }
        args["path"] = json!(self.file_path(runtime, &args["path"])?);
        let (reader, root) = match &self.external {
            Some((reader, _, _)) if Path::new(args["path"].as_str().unwrap_or_default()).starts_with(&self.execution) => (reader, &self.execution),
            _ => (&self.reader, &self.workspace),
        };
        if self.assistant && !Path::new(args["path"].as_str().unwrap_or_default()).starts_with(root)
            && let Some(result)=runtime.read_assistant_child_path(self.task.principal().workspace_id(),&self.workspace,&args){return Ok(result);}
        let mut result = reader.execute(&args);
        absolute_result(&mut result, root);
        Ok(result)
    }

    pub(super) fn write(
        &self, runtime: &Runtime, data: &Path, anchor: Option<&str>,
        id: &str, name: &str, mut args: Value, history: &[Value],
    ) -> Result<Value, String> {
        if !self.can_write(){return Err("This child has read-only workspace access".into());}
        args["file_path"] = json!(self.file_path(runtime, &args["file_path"])?);
        let request = ToolRequest {
            tool_call_id: id.into(), tool_name: name.into(),
            arguments: args.as_object().cloned().ok_or("参数必须为对象。")?,
            preview: Default::default(), approval_type: ApprovalType::SandboxWrite, browser_site: None,
        };
        let target = request.arguments["file_path"].as_str().ok_or("缺少文件路径参数。")?;
        if self.assistant && !Path::new(target).starts_with(&self.workspace){
            return runtime.write_assistant_child_path(self.task.principal().workspace_id(),&self.workspace,&request,&self.task,history);
        }
        let (reader, read_root, writer, task, root) = match &self.external {
            Some((reader, writer, task)) if Path::new(target).starts_with(&self.execution) => {
                (reader, &self.execution, writer, task, &self.execution)
            }
            _ => (&self.reader, &self.workspace, &self.writer, &self.task, &self.writer_root),
        };
        let scope = exempt_workspace_write(task, &request).map_err(|error| error.to_string())?;
        let absolute = read_root.join(reader.checked_relative_path(target)?);
        if !absolute.starts_with(root) { return Err(INVALID_SCOPE.into()); }
        // Express the path relative to the actual active root where possible.
        // Explicitly permitted writes outside it remain relative to their writer capability.
        let tracking_root = if self.execution.starts_with(root) && absolute.starts_with(&self.execution) {
            &self.execution
        } else { root };
        let relative = absolute.strip_prefix(tracking_root).expect("checked writer root");
        let tracked = anchor.zip(portable_path(relative));
        let mut pending = None;
        if let Some((anchor, path)) = &tracked
            && let Some(capture) = ActorCapture::for_child(runtime, task.principal().workspace_id(),
                task.conversation_id(), task.task_id(), anchor).map_err(|error| error.message)? {
            pending = Some(capture.begin(tracking_root, std::slice::from_ref(path)).map_err(|error| error.to_string())?);
        }
        let archive = tracked.is_some() && modify_history_enabled(data);
        let (mut result, receipt) = if archive {
            writer.execute_recorded(scope, task.conversation_id(), history)
        } else { (writer.execute(scope, task.conversation_id(), history), None) };
        if let Some(pending) = pending
            && let Err(error) = pending.finish() {
            result["versioning_error"] = json!(format!("无法结算子智能体文件撤回记录：{error}"));
        }
        if result["success"] == true && !self.assistant
            && let Some(path) = portable_path(absolute.strip_prefix(&self.execution)
                .or_else(|_| absolute.strip_prefix(&self.workspace)).unwrap_or(&absolute)) {
            let base = if absolute.starts_with(&self.execution) { &self.execution } else { &self.workspace };
            if let Err(error) = runtime.record_child_file(task.principal().workspace_id(), task.conversation_id(),
                base, &path, if name == "edit_file" { "edit" } else { "write" }) {
                result["file_record_error"] = json!(error.message);
            }
        }
        if let Some((anchor, path)) = tracked
            && let Some(receipt) = receipt
            && let Err(error) = super::modify_history::record(&self.workspace, task.conversation_id(),
                task.task_id(), anchor, tracking_root, &path, receipt) {
            result["edit_history_error"] = json!(format!("无法保存子智能体修改记录：{error}"));
        }
        absolute_result(&mut result, root);
        Ok(result)
    }
}

fn portable_path(path: &Path) -> Option<String> {
    let parts = path.components().map(|component| match component {
        Component::Normal(name) => name.to_str().filter(|name| {
            !name.contains(['\\', ':']) && !name.eq_ignore_ascii_case(".git") && !name.eq_ignore_ascii_case(".astrion")
        }),
        _ => None,
    }).collect::<Option<Vec<_>>>()?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn absolute_result(result: &mut Value, base: &Path) {
    if let Some(path) = result["path"].as_str() {
        result["path"] = json!(base.join(path));
    }
}
