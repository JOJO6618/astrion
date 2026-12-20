//! Conversation-owned Host processes. Runtime admission supplies all authority.

pub(crate) mod policy;
pub mod data_guard;
#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(any(windows, test))]
pub(crate) mod windows_plan;
mod process;
mod tools;

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    io,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub(crate) fn interrupted_tool() -> Value {
    json!({"success":false,"error_code":"interrupted_by_guidance",
        "message":"用户发送了引导消息，工具执行已中断。请根据用户的最新引导继续工作。"})
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    Sandbox,
    Direct,
}

pub(crate) type Capture = Box<dyn FnOnce(&Path, &[String]) -> io::Result<Settlement> + Send>;

pub(crate) use policy::{Network, SandboxAccess, terminal_allowed};
use policy::{HostPolicy, denied};
use process::{Process, Settlement, Status, now};
pub(crate) use tools::{Invocation, child_schemas, schemas, tools_category};

const TERMINALS: usize = 3;
const BACKGROUND_WAIT: Duration = Duration::from_secs(5);
const MONITOR_LIMIT: usize = 120;

#[derive(Clone, Hash, PartialEq, Eq)]
pub(crate) struct Owner {
    pub(crate) user: String,
    pub(crate) workspace_id: String,
    pub(crate) workspace: PathBuf,
    pub(crate) conversation: String,
    pub(crate) actor: Option<String>,
}

/// A regular Host file pinned by identity when a mount is opened.
pub(crate) struct FileMount {
    pub(crate) path: PathBuf,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) identity: [u64; 2],
}

#[derive(PartialEq, Eq)]
pub(crate) struct Scope {
    pub(crate) owner: Owner,
    pub(crate) execution_root: PathBuf,
    pub(crate) access: SandboxAccess,
    pub(crate) mode: ExecutionMode,
    pub(crate) approval_required: bool,
}

#[derive(Default)]
pub struct ProcessResources {
    policy: Option<HostPolicy>,
    assistant_scope: Option<(Vec<PathBuf>,Vec<PathBuf>,Vec<PathBuf>)>,
    closing: bool,
    conversations: HashMap<Owner, Resources>,
    monitor: VecDeque<MonitorEntry>,
}

#[derive(Default)]
struct Resources {
    terminals: BTreeMap<String, Terminal>,
    terminal_scope: Option<PathBuf>,
    active: Option<String>,
    background: Vec<Background>,
    foreground: Vec<Arc<Process>>,
}

struct Terminal {
    process: Arc<Process>,
    cwd: PathBuf,
    access: SandboxAccess,
    mode: ExecutionMode,
}

struct Background {
    id: String,
    cwd: PathBuf,
    command: String,
    timeout: Duration,
    process: Arc<Process>,
    consumed: bool,
    suppress_notice: bool,
}

struct MonitorEntry {
    owner: Owner,
    id: String,
    before: Option<Value>,
    after: Option<Value>,
}

#[derive(Clone, Copy)]
pub enum MonitorStage { Before, After }

impl MonitorStage {
    pub(crate) fn text(self) -> &'static str {
        match self { Self::Before => "before", Self::After => "after" }
    }
}

impl ProcessResources {
    pub(crate) fn configure(&mut self, deploy: &Path, data: &Path) -> io::Result<()> {
        if self.closing || self.policy.is_some() {
            return Err(denied("Host process configuration is already fixed"));
        }
        self.policy = Some(HostPolicy::new(deploy, data)?);
        Ok(())
    }

    pub(crate) fn configure_assistant(&mut self,workspaces:Vec<PathBuf>,writable:Vec<PathBuf>,readable:Vec<PathBuf>){
        self.assistant_scope=Some((workspaces,writable,readable));
    }

    pub(crate) fn configure_isolated(&mut self, deploy: &Path, data: &Path) -> io::Result<()> {
        self.configure(deploy, data)?;
        self.policy.as_mut().expect("configured policy").isolate();
        Ok(())
    }

    pub(crate) fn available(&self) -> bool {
        !self.closing && self.policy.as_ref().is_some_and(HostPolicy::supports_processes)
    }

    pub(crate) fn data_guard(&self) -> Option<&data_guard::DataGuard> {
        self.policy.as_ref().map(|policy| policy.guard.as_ref())
    }

    pub(crate) fn deployment(&self) -> Option<&Path> {
        self.policy.as_ref().map(HostPolicy::deploy)
    }

    pub(crate) fn available_mode(&self, mode: ExecutionMode) -> bool {
        match mode {
            ExecutionMode::Sandbox => self.available(),
            ExecutionMode::Direct => !self.closing && self.policy.as_ref().is_some_and(HostPolicy::supports_direct),
        }
    }

    #[cfg(test)]
    pub(crate) fn start(&mut self, scope: Scope, call: Invocation) -> io::Result<Operation> {
        self.start_scoped(scope, call, None, &[], None, None)
    }

    pub(crate) fn start_with_attachments(
        &mut self, scope: Scope, call: Invocation, attachments: &[FileMount], capture: Option<Capture>,
    ) -> io::Result<Operation> {
        if !attachments.is_empty() && scope.owner.actor.is_some() {
            return Err(denied("Attachment access belongs to the main conversation"));
        }
        self.start_scoped(scope, call, None, attachments, capture, None)
    }

    pub(crate) fn start_child(
        &mut self, scope: Scope, call: Invocation, fixed_write_root: Option<&Path>, capture: Option<Capture>,
        external_checkout: Option<&Path>,
    ) -> io::Result<Operation> {
        if scope.owner.actor.is_none() || matches!(call, Invocation::Command { background: true, .. }
            | Invocation::Command { full_access: true, .. } | Invocation::Wait { .. } | Invocation::Sleep { .. })
        {
            return Err(denied("The requested process capability is not available for this child"));
        }
        self.start_scoped(scope, call, fixed_write_root, &[], capture, external_checkout)
    }

    fn start_scoped(
        &mut self, scope: Scope, call: Invocation, fixed_write_root: Option<&Path>, attachments: &[FileMount],
        capture: Option<Capture>, external_checkout: Option<&Path>,
    ) -> io::Result<Operation> {
        if !self.available_mode(scope.mode) { return Err(denied("The selected Host execution environment is unavailable")); }
        let base = self.policy.as_ref().expect("available process policy");
        let assistant_policy=if scope.owner.workspace_id=="asta" && scope.owner.actor.is_none(){
            self.assistant_scope.as_ref().map(|(workspaces,writable,readable)|base.for_assistant(workspaces,writable,readable))
        } else {None};
        let policy=assistant_policy.as_ref().unwrap_or(base);
        if call.requires_terminal_panel() && !policy.terminal_allowed()? {
            return Err(denied("Realtime terminal has been disabled by the administrator"));
        }
        if scope.approval_required && (matches!(call, Invocation::Command { .. } | Invocation::Open { .. } | Invocation::Close { .. } | Invocation::Reset { .. } | Invocation::List)
            || scope.mode == ExecutionMode::Direct && matches!(call, Invocation::Input { .. }))
        {
            return Err(denied("Required process approval is unavailable"));
        }
        let owner = scope.owner;
        let process_workspace = external_checkout.unwrap_or(&owner.workspace);
        let records = self.conversations.entry(owner.clone()).or_default();
        records.foreground.retain(|process| process.state().status == Status::Running);
        // The shell cannot change its security profile. Close sessions whose
        // captured mode or network policy no longer equals current authority.
        if call.requires_terminal_panel() {
            let moved = records.terminal_scope.as_ref().is_some_and(|root| root != &scope.execution_root);
            records.terminals.retain(|_, terminal| {
                if !moved && terminal.access == scope.access && terminal.mode == scope.mode { return true; }
                terminal.process.cancel();
                terminal.process.wait_blocking();
                false
            });
            records.terminal_scope = Some(scope.execution_root.clone());
            records.reselect();
        }
        let operation = match call {
            Invocation::Command { command, timeout, background, full_access, modified_files } => {
                if full_access && scope.mode != ExecutionMode::Direct {
                    return Err(denied("A full-access command requires its own execution grant"));
                }
                policy.validate_command(&command)?;
                let plan = policy.command(process_workspace, &scope.execution_root, scope.access, scope.mode,
                    Some(&command), fixed_write_root, owner.actor.is_none(), attachments, &modified_files)?;
                let settlement: Option<Settlement> = if modified_files.is_empty() {
                    None
                } else {
                    let cwd = plan.get_current_dir().ok_or_else(|| io::Error::other("Missing process cwd"))?;
                    capture.map(|capture| {
                        #[cfg(target_os = "macos")]
                        let read_check = policy::SeatbeltReadCheck::from_plan(&plan, cwd, &modified_files)?;
                        #[cfg(target_os = "macos")]
                        if let Some(check) = &read_check { check.check()?; }
                        // Match main worktree file edits and their existing archive format.
                        let root = if owner.actor.is_none() && cwd == scope.execution_root && cwd != process_workspace {
                            crate::project_git::path_for_git(cwd)
                        } else {
                            std::borrow::Cow::Borrowed(cwd)
                        };
                        let settle = capture(&root, &modified_files)?;
                        Ok::<Settlement, io::Error>(Box::new(move || {
                            #[cfg(target_os = "macos")]
                            if let Some(check) = &read_check { check.check()?; }
                            settle()
                        }))
                    }).transpose()?
                };
                let process = Process::spawn(plan, Some(timeout), false, settlement)?;
                let row = Background { id: format!("cmd_{}", Uuid::new_v4().simple()), cwd: scope.execution_root.clone(), command, timeout,
                    process: process.clone(), consumed: false, suppress_notice: false };
                let guard = CancelOnDrop(Some(process));
                if background {
                    records.background.push(row.clone());
                } else {
                    records.foreground.push(row.process.clone());
                }
                Operation::Command { owner, row, background, guard }
            }
            Invocation::Open { name, cwd } => {
                if records.terminals.contains_key(&name) { return Err(denied("Terminal session already exists")); }
                if records.terminals.len() >= TERMINALS { return Err(denied("Maximum terminal session count reached")); }
                let cwd = terminal_cwd(process_workspace, &scope.execution_root, &cwd)?;
                let terminal = Terminal::start(policy, process_workspace, cwd, scope.access, scope.mode,
                    fixed_write_root, owner.actor.is_none(), attachments)?;
                let output = terminal_result("open", &name, &terminal);
                records.terminals.insert(name.clone(), terminal);
                records.active = Some(name);
                Operation::Ready(output)
            }
            Invocation::Close { name } => {
                let terminal = records.terminals.remove(&name).ok_or_else(terminal_missing)?;
                terminal.process.cancel();
                terminal.process.wait_blocking();
                records.reselect();
                Operation::Ready(json!({"success":true,"action":"close","session":name,"new_active":records.active}))
            }
            Invocation::Reset { name } => {
                let name = records.terminal_name(name.as_deref())?.to_owned();
                let cwd = records.terminals[&name].cwd.clone();
                let previous = records.terminals.remove(&name).expect("existing session");
                previous.process.cancel();
                previous.process.wait_blocking();
                records.reselect();
                let terminal = Terminal::start(policy, process_workspace, cwd, scope.access, scope.mode,
                    fixed_write_root, owner.actor.is_none(), attachments)?;
                let output = terminal_result("reset", &name, &terminal);
                records.terminals.insert(name.clone(), terminal);
                records.active = Some(name);
                Operation::Ready(output)
            }
            Invocation::List => {
                let mut result = records.terminal_list();
                result["action"] = json!("list");
                Operation::Ready(result)
            }
            Invocation::Input { name, command, wait } => {
                policy.validate_command(&command)?;
                let terminal = &records.terminals[records.terminal_name(Some(&name))?];
                let process = terminal.process.clone();
                let cursor = process.input(&command)?;
                Operation::Input { name, process, cursor, wait }
            }
            Invocation::Snapshot { name, lines, max_chars } => {
                let key = records.terminal_name(name.as_deref())?;
                Operation::Ready(records.terminals[key].snapshot(key, lines, max_chars))
            }
            Invocation::Wait { id } => Operation::Wait { owner, row: records.background(&id)?.clone() },
            Invocation::Sleep { wait } => Operation::Sleep(wait),
        };
        Ok(operation)
    }

    pub(crate) fn terminal_list(&self, owner: Option<&Owner>) -> Value {
        owner.and_then(|owner| self.conversations.get(owner)).map(Resources::terminal_list)
            .unwrap_or_else(|| json!({"sessions":[],"active":null,"total":0}))
    }

    pub(crate) fn terminal_output(&self, owner: &Owner, name: &str, lines: usize) -> io::Result<Value> {
        let terminal = self.conversations.get(owner).and_then(|resources| resources.terminals.get(name))
            .ok_or_else(terminal_missing)?;
        Ok(terminal.snapshot(name, Some(lines), 100_000))
    }

    pub(crate) fn background_list(&self, owner: Option<&Owner>, limit: usize) -> Value {
        let data: Vec<_> = owner.and_then(|owner| self.conversations.get(owner).map(|records| (owner, records)))
            .into_iter().flat_map(|(owner, records)| records.background.iter().rev().take(limit)
                .map(|row| row.project(owner, false))).collect();
        json!({"success":true,"data":data})
    }

    /// Child and main resources share the same workspace/conversation identity.
    /// Only a running background process or a live shell still in the departing
    /// tree counts: terminal notices do not keep a worktree occupied.
    pub(crate) fn worktree_busy(
        &self, workspace_id: &str, workspace: &Path, conversation: &str, root: &Path,
    ) -> (bool, Option<String>) {
        let root = crate::project_git::path_for_git(root);
        let mut background = false;
        let mut terminal = None;
        for (owner, resources) in &self.conversations {
            if owner.workspace_id != workspace_id || owner.workspace != workspace || owner.conversation != conversation {
                continue;
            }
            background |= resources.background.iter().any(|row| crate::project_git::path_for_git(&row.cwd).starts_with(&root)
                && row.process.state().status == Status::Running);
            if terminal.is_none() && (owner.actor.is_none() || resources.terminal_scope.as_deref().map(crate::project_git::path_for_git).as_ref() == Some(&root)) {
                terminal = resources.terminals.iter()
                    .find(|(_, shell)| crate::project_git::path_for_git(&shell.cwd).starts_with(&root) && shell.process.state().status == Status::Running)
                    .map(|(name, _)| name.clone());
            }
        }
        (background, terminal)
    }

    pub(crate) fn worktree_busy_for_other_actor(&self, root: &Path, actor: &str) -> bool {
        let root = crate::project_git::path_for_git(root);
        self.conversations.iter().any(|(owner, resources)| {
            owner.actor.as_deref() != Some(actor)
                && (resources.background.iter().any(|row| crate::project_git::path_for_git(&row.cwd).starts_with(&root)
                    && row.process.state().status == Status::Running)
                    || (owner.actor.is_none() || resources.terminal_scope.as_deref().map(crate::project_git::path_for_git).as_ref() == Some(&root))
                        && resources.terminals.values().any(|shell| crate::project_git::path_for_git(&shell.cwd).starts_with(&root)
                            && shell.process.state().status == Status::Running))
        })
    }

    pub(crate) fn child_worktree_busy(&self, root: &Path, actor: &str) -> bool {
        let root = crate::project_git::path_for_git(root);
        self.conversations.iter().any(|(owner, resources)| {
            owner.actor.as_deref() == Some(actor)
                && resources.terminals.values().any(|terminal| crate::project_git::path_for_git(&terminal.cwd).starts_with(&root)
                    && terminal.process.state().status == Status::Running)
        })
    }

    pub(crate) fn versioning_busy(&self, workspace: &str, conversation: &str) -> bool {
        self.versioning_processes_running(workspace, conversation)
            || self.conversations.keys().any(|owner| {
                owner.workspace_id == workspace && owner.conversation == conversation
                    && owner.actor.is_none() && self.has_notices(owner)
            })
    }

    // Persistent terminals stay attached across restores, including interrupted restores.
    pub(crate) fn versioning_processes_running(&self, workspace: &str, conversation: &str) -> bool {
        self.conversations.iter().any(|(owner, resources)| {
            owner.workspace_id == workspace && owner.conversation == conversation
                && resources.command_processes().any(|process| process.state().status == Status::Running)
        })
    }

    pub(crate) fn has_pending(&self, owner: &Owner) -> bool {
        self.conversations.get(owner).is_some_and(|records| records.background.iter().any(|row| {
            row.process.state().status == Status::Running || !(row.consumed || row.suppress_notice)
        }))
    }

    pub(crate) fn has_notices(&self, owner: &Owner) -> bool {
        self.conversations.get(owner).is_some_and(|records| {
            records.background.iter().any(|row| !row.consumed && !row.suppress_notice && row.process.state().status != Status::Running)
        })
    }

    /// Only existing process owners can be candidates for server-side notice delivery.
    pub(crate) fn ready_notice_owners(&self) -> Vec<Owner> {
        self.conversations.keys().filter(|owner| {
            owner.actor.is_none() && self.has_notices(owner)
        }).cloned().collect()
    }

    pub(crate) fn background_detail(&self, owner: &Owner, id: &str) -> io::Result<Value> {
        Ok(json!({"success":true,"data":self.background(owner, id)?.project(owner, true)}))
    }

    pub(crate) fn cancel_background(&mut self, owner: &Owner, id: &str) -> io::Result<PendingCancellation> {
        let row = self.conversations.get_mut(owner).and_then(|records| {
            records.background.iter_mut().find(|row| row.id == id)
        }).ok_or_else(background_missing)?;
        // The initiating user sees the cancellation result in the REST response.
        row.suppress_notice = true;
        row.process.cancel();
        Ok(PendingCancellation(row.clone()))
    }

    fn background(&self, owner: &Owner, id: &str) -> io::Result<&Background> {
        self.conversations.get(owner).ok_or_else(background_missing)?.background(id)
    }

    pub(crate) fn consume(&mut self, owner: &Owner, id: &str) {
        if let Some(row) = self.conversations.get_mut(owner).and_then(|records| records.background.iter_mut().find(|row| row.id == id))
            && row.process.state().status != Status::Running
        {
            row.consumed = true;
        }
    }

    pub(crate) fn pending_notices(&self, owner: &Owner, limit: usize) -> Vec<Value> {
        self.conversations.get(owner).into_iter().flat_map(|records| &records.background)
            .filter(|row| !row.consumed && !row.suppress_notice && row.process.state().status != Status::Running)
            .take(limit).map(|row| row.result(true)).collect()
    }

    pub(crate) fn take_notices(&mut self, owner: &Owner) -> Vec<Value> {
        let Some(records) = self.conversations.get_mut(owner) else { return Vec::new() };
        records.background.iter_mut().filter_map(|row| {
            if row.consumed || row.suppress_notice || row.process.state().status == Status::Running { return None; }
            row.consumed = true;
            Some(row.result(true))
        }).collect()
    }

    pub(crate) fn restore_notices(&mut self, owner: &Owner, ids: &[String]) {
        if let Some(records) = self.conversations.get_mut(owner) {
            for row in &mut records.background {
                if ids.contains(&row.id) { row.consumed = false; }
            }
        }
    }

    pub(crate) fn stop_background(&mut self, owner: &Owner) -> usize {
        let Some(records) = self.conversations.get_mut(owner) else { return 0 };
        let running: Vec<_> = records.background.iter().filter(|row| row.process.state().status == Status::Running).collect();
        for row in &running { row.process.cancel(); }
        for row in &running { row.process.wait_blocking(); }
        let stopped = running.len();
        for row in &mut records.background {
            if row.process.state().status != Status::Running { row.consumed = true; }
        }
        stopped
    }

    pub(crate) fn close_conversation(&mut self, workspace: &str, conversation: Option<&str>) {
        self.conversations.retain(|owner, resources| {
            if owner.workspace_id != workspace || conversation.is_some_and(|id| owner.conversation != id) { return true; }
            resources.cancel_all();
            resources.wait_all();
            false
        });
        self.monitor.retain(|entry| entry.owner.workspace_id != workspace || conversation.is_some_and(|id| entry.owner.conversation != id));
    }

    pub(crate) fn close_child(&mut self, workspace: &str, conversation: &str, actor: &str) {
        self.conversations.retain(|owner, resources| {
            if owner.workspace_id != workspace || owner.conversation != conversation || owner.actor.as_deref() != Some(actor) {
                return true;
            }
            resources.cancel_all();
            resources.wait_all();
            false
        });
    }

    pub(crate) fn close_terminals(&mut self, workspace: Option<&str>, conversation: Option<&str>) {
        for (owner, resources) in &mut self.conversations {
            if workspace.is_some_and(|workspace| workspace != owner.workspace_id)
                || conversation.is_some_and(|conversation| conversation != owner.conversation)
            {
                continue;
            }
            let terminals = std::mem::take(&mut resources.terminals);
            for terminal in terminals.values() { terminal.process.cancel(); }
            for terminal in terminals.values() { terminal.process.wait_blocking(); }
            resources.active = None;
        }
    }

    pub(crate) fn shutdown(&mut self) {
        self.closing = true;
        for resources in self.conversations.values() { resources.cancel_all(); }
        for resources in self.conversations.values() { resources.wait_all(); }
        self.conversations.clear();
        self.monitor.clear();
    }

    pub(crate) fn record_monitor(&mut self, owner: Owner, id: &str, stage: MonitorStage, snapshot: Value) {
        if self.closing || !snapshot["content"].as_str().is_some_and(|content| !content.is_empty()) { return; }
        let mut entry = self.monitor.iter().position(|row| row.owner == owner && row.id == id)
            .and_then(|index| self.monitor.remove(index))
            .unwrap_or_else(|| MonitorEntry { owner, id: id.into(), before: None, after: None });
        match stage { MonitorStage::Before => entry.before = Some(snapshot), MonitorStage::After => entry.after = Some(snapshot) }
        if self.monitor.len() == MONITOR_LIMIT { self.monitor.pop_front(); }
        self.monitor.push_back(entry);
    }

    pub(crate) fn monitor(&self, user: &str, id: &str, stage: MonitorStage) -> Option<(&Owner, Value)> {
        let entry = self.monitor.iter().find(|entry| entry.owner.user == user && entry.id == id)?;
        let snapshot = match stage { MonitorStage::Before => &entry.before, MonitorStage::After => &entry.after };
        Some((&entry.owner, snapshot.clone()?))
    }
}

impl Drop for ProcessResources {
    fn drop(&mut self) { self.shutdown(); }
}

impl Resources {
    fn terminal_name<'a>(&'a self, requested: Option<&'a str>) -> io::Result<&'a str> {
        requested.or(self.active.as_deref()).filter(|name| self.terminals.contains_key(*name))
            .ok_or_else(terminal_missing)
    }

    fn reselect(&mut self) {
        if self.active.as_ref().is_none_or(|active| !self.terminals.contains_key(active)) {
            self.active = self.terminals.keys().next().cloned();
        }
    }

    fn terminal_list(&self) -> Value {
        let sessions: Vec<_> = self.terminals.iter().map(|(name, terminal)| {
            let state = terminal.process.state();
            json!({
                "session_name":name,"is_active":self.active.as_ref()==Some(name),"working_dir":terminal.cwd,
                "shell":terminal.shell(),"execution_mode":terminal.mode_name(),"is_running":state.status==Status::Running,
                "is_interactive":state.interactive(),"last_command":state.last_command,"command_count":state.command_count,
                "buffer_size":state.output.len(),"last_activity":iso_time(state.updated_at),"start_time":iso_time(state.created_at),
                "uptime_seconds":now()-state.created_at,"seconds_since_last_output":state.last_output_at.map(|at| now()-at),
                "echo_loop_detected":false,
            })
        }).collect();
        json!({"success":true,"sessions":sessions,"active":self.active,"total":sessions.len(),"max_allowed":TERMINALS})
    }

    fn background(&self, id: &str) -> io::Result<&Background> {
        self.background.iter().find(|row| row.id == id).ok_or_else(background_missing)
    }

    fn command_processes(&self) -> impl Iterator<Item = &Process> {
        self.foreground.iter().map(Arc::as_ref)
            .chain(self.background.iter().map(|row| row.process.as_ref()))
    }

    fn processes(&self) -> impl Iterator<Item = &Process> {
        self.command_processes()
            .chain(self.terminals.values().map(|terminal| terminal.process.as_ref()))
    }

    fn cancel_all(&self) { for process in self.processes() { process.cancel(); } }
    fn wait_all(&self) { for process in self.processes() { process.wait_blocking(); } }
}

impl Terminal {
    fn start(policy: &HostPolicy, workspace: &Path, cwd: PathBuf, access: SandboxAccess, mode: ExecutionMode,
        fixed_write_root: Option<&Path>, include_memory: bool, attachments: &[FileMount]) -> io::Result<Self> {
        let command = policy.command(workspace, &cwd, access, mode, None, fixed_write_root, include_memory, attachments, &[])?;
        let cmd = cfg!(windows) && mode == ExecutionMode::Direct;
        Ok(Self { process: Process::spawn(command, None, cmd, None)?, cwd, access, mode })
    }

    fn shell(&self) -> &'static str {
        if cfg!(windows) && self.mode == ExecutionMode::Direct { "cmd.exe" } else { "/bin/bash" }
    }

    fn mode_name(&self) -> &'static str {
        match self.mode { ExecutionMode::Sandbox => "sandbox", ExecutionMode::Direct => "direct" }
    }

    fn snapshot(&self, name: &str, lines: Option<usize>, max_chars: usize) -> Value {
        let state = self.process.state();
        let buffer = state.output.text(0);
        let first = lines.and_then(|lines| buffer.trim_end_matches('\n').rmatch_indices('\n').nth(lines.saturating_sub(1)))
            .map_or(0, |(index, _)| index + 1);
        let output = &buffer[first..];
        let char_start = output.char_indices().rev().nth(max_chars).map_or(0, |(index, ch)| index + ch.len_utf8());
        let output = &output[char_start..];
        json!({
            "success":true,"session":name,"output":output,"is_interactive":state.interactive(),
            "last_command":state.last_command,"last_event_time":state.last_output_at,
            "seconds_since_last_output":state.last_output_at.map(|at| now()-at),"lines_returned":output.lines().count(),
            "truncated":state.output.truncated() || first > 0 || char_start > 0,"echo_loop_detected":false,
        })
    }
}

fn terminal_cwd(workspace: &Path, root: &Path, requested: &Path) -> io::Result<PathBuf> {
    if requested.components().any(|part| !matches!(part, Component::Normal(_) | Component::CurDir)) {
        return Err(denied("Terminal working directory must stay in the workspace"));
    }
    let path = root.join(requested);
    let cwd = path.canonicalize()?;
    if !cwd.is_dir() || !cwd.starts_with(workspace) || !cwd.starts_with(root) {
        return Err(denied("Terminal working directory must stay in the execution root"));
    }
    Ok(cwd)
}

fn terminal_result(action: &str, name: &str, terminal: &Terminal) -> Value {
    json!({"success":true,"action":action,"session":name,"working_dir":terminal.cwd,
        "shell":terminal.shell(),"execution_mode":terminal.mode_name()})
}

fn terminal_missing() -> io::Error { io::Error::new(io::ErrorKind::NotFound, "Terminal session not found") }
fn background_missing() -> io::Error { io::Error::new(io::ErrorKind::NotFound, "Background command not found") }

impl Clone for Background {
    fn clone(&self) -> Self {
        Self { id: self.id.clone(), cwd: self.cwd.clone(), command: self.command.clone(), timeout: self.timeout, process: self.process.clone(),
            consumed: self.consumed, suppress_notice: self.suppress_notice }
    }
}

impl Background {
    fn project(&self, owner: &Owner, detail: bool) -> Value {
        let state = self.process.state();
        let mut data = json!({
            "command_id":self.id,"status":state.status.text(),"command":self.command,"conversation_id":owner.conversation,
            "created_at":state.created_at,"updated_at":state.updated_at,"finished_at":state.finished_at,
            "timeout":self.timeout.as_secs_f64(),"return_code":state.return_code,"run_in_background":true,
            "notice_pending":state.status!=Status::Running && !self.consumed && !self.suppress_notice,
        });
        if detail {
            data["message"] = json!(state.message);
            data["output"] = json!(state.output.text(0));
            if let Some(error) = &state.versioning_error { data["versioning_error"] = json!(error); }
        }
        data
    }

    fn result(&self, background: bool) -> Value {
        let state = self.process.state();
        let running = state.status == Status::Running;
        let mut result = json!({
            "success":running || state.status==Status::Completed,"status":if running { "running_background" } else { state.status.text() },
            "command":self.command,"output":state.output.text(0),"return_code":state.return_code,
            "timeout":self.timeout.as_secs_f64(),"truncated":state.output.truncated(),
            "elapsed_ms":((state.finished_at.unwrap_or_else(now)-state.created_at)*1000.0).max(0.0) as u64,
        });
        if let Some(message) = &state.message { result["message"] = json!(message); }
        if let Some(error) = &state.versioning_error { result["versioning_error"] = json!(error); }
        if let Some(archive) = &state.edit_archive { result["edit_archive"] = archive.clone(); }
        if background {
            result["command_id"] = json!(self.id);
            result["run_in_background"] = json!(true);
            result["background_task_created"] = json!(running);
        }
        result
    }
}

pub(crate) struct PendingCancellation(Background);

impl PendingCancellation {
    pub(crate) async fn finish(self) -> io::Result<Value> {
        self.0.process.wait().await;
        self.result()
    }

    pub(crate) fn finish_blocking(self) -> io::Result<Value> {
        self.0.process.wait_blocking();
        self.result()
    }

    fn result(self) -> io::Result<Value> {
        let state = self.0.process.state();
        if state.status == Status::Failed && state.message.as_deref().is_some_and(|value| value.starts_with("Process supervision failed")) {
            return Err(io::Error::other("Could not verify background process termination"));
        }
        let mut data = json!({"command_id":self.0.id,"status":state.status.text()});
        if let Some(error) = &state.versioning_error { data["versioning_error"] = json!(error); }
        if let Some(archive) = &state.edit_archive { data["edit_archive"] = archive.clone(); }
        Ok(json!({"success":true,"data":data}))
    }
}

pub(crate) enum Operation {
    Ready(Value),
    Command { owner: Owner, row: Background, background: bool, guard: CancelOnDrop },
    Input { name: String, process: Arc<Process>, cursor: u64, wait: Duration },
    Wait { owner: Owner, row: Background },
    Sleep(Duration),
}

pub(crate) struct CancelOnDrop(Option<Arc<Process>>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(process) = &self.0 {
            process.cancel();
            process.wait_blocking();
        }
    }
}

impl Operation {
    pub(crate) async fn finish(self) -> (Value, Option<(Owner, String)>) {
        self.finish_with_interrupt(&CancellationToken::new()).await
    }

    pub(crate) async fn finish_with_interrupt(self, interrupt: &CancellationToken) -> (Value, Option<(Owner, String)>) {
        match self {
            Self::Ready(result) => (result, None),
            Self::Command { owner, row, background, mut guard } => {
                let finished = async {
                    if background {
                        let _ = tokio::time::timeout(BACKGROUND_WAIT, row.process.wait()).await;
                    } else {
                        row.process.wait().await;
                    }
                };
                let interrupted = tokio::select! {
                    biased;
                    _ = finished => false,
                    _ = interrupt.cancelled() => {
                        row.process.cancel();
                        row.process.wait().await;
                        true
                    }
                };
                let mut result = row.result(background);
                if interrupted && result["status"] == "cancelled" {
                    let notice = interrupted_tool();
                    result["error_code"] = notice["error_code"].clone();
                    result["message"] = notice["message"].clone();
                }
                guard.0.take();
                let claim = (background && result["background_task_created"] == false).then_some((owner, row.id));
                (result, claim)
            }
            Self::Input { name, process, cursor, wait } => {
                let timed_out = tokio::select! {
                    biased;
                    result = tokio::time::timeout(wait, process.wait_input()) => result.is_err(),
                    _ = interrupt.cancelled() => {
                        let state = process.state();
                        let mut result = interrupted_tool();
                        result["session"] = json!(name);
                        result["output"] = json!(state.output.text(cursor));
                        result["message"] = json!("用户发送了引导消息，已停止等待终端输出。已提交的命令可能仍在终端执行。请根据用户的最新引导继续工作。");
                        return (result, None);
                    }
                };
                let state = process.state();
                (json!({"success":true,"session":name,"command":state.last_command,"output":state.output.text(cursor),
                    "status":if timed_out { "timeout" } else { "completed" },"output_wait":wait.as_secs_f64(),
                    "timeout":wait.as_secs_f64(),"is_interactive":state.interactive()}), None)
            }
            Self::Wait { owner, row } => {
                tokio::select! {
                    biased;
                    _ = row.process.wait() => {}
                    _ = interrupt.cancelled() => {
                        let mut result = interrupted_tool();
                        result["command_id"] = json!(row.id);
                        result["message"] = json!("用户发送了引导消息，已停止等待后台命令。后台命令可继续运行。请根据用户的最新引导继续工作。");
                        return (result, None);
                    }
                }
                let result = row.result(true);
                (json!({"success":result["success"],"mode":"wait_runcommand_id","command_id":row.id,"result":result}), Some((owner, row.id)))
            }
            Self::Sleep(wait) => {
                tokio::select! {
                    biased;
                    _ = tokio::time::sleep(wait) => (json!({"success":true,"message":format!("Waited {} seconds", wait.as_secs_f64())}), None),
                    _ = interrupt.cancelled() => (interrupted_tool(), None),
                }
            }
        }
    }
}

fn iso_time(timestamp: f64) -> Option<String> {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    OffsetDateTime::from_unix_timestamp_nanos((timestamp * 1_000_000_000.0) as i128).ok()?.format(&Rfc3339).ok()
}

#[cfg(all(test, unix))]
#[path = "../../../test/2026-11-27_Rust工作树活动退出/worktree_process_contract.rs"]
mod worktree_process_contract;
