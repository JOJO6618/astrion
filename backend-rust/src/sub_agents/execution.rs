use std::{collections::{HashMap, HashSet}, io, ops::{Deref, DerefMut}, path::{Path, PathBuf}, sync::{Arc, Mutex, MutexGuard}, time::{Duration, SystemTime, UNIX_EPOCH}};

use serde_json::{Map, Value, json};
use jiff::{Timestamp, tz::TimeZone};
use tokio::{runtime::Handle, sync::{oneshot, watch}, time::Instant};

use crate::{catalog::CatalogSource, runtime::ModelConfig, workspace_catalog::RegisteredWorkspace};

use super::{Record, Records, SubAgents, history::{Checkpoint, remember_report}, normalize_conversation, owns_path, running, string,
    protocol::{self, NoticeType, message_id, notice},
    history_gate::{ActorGate, ActorLease}, registry::ParentDocument, scope::{Access, ChildScope, ParentAccess, identity, working_directory},
    worker::{self, Context}, parent_locks::Scope,
};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
pub(super) struct Execution {
    pub(super) states: Mutex<HashMap<String, Arc<Mutex<Live>>>>,
    pub(super) shutting_down: AtomicBool,
    pub(super) actor_gate: ActorGate,
    pub(super) catalog: Option<CatalogSource>,
    pub(super) fixed_model: Option<ModelConfig>,
    pub(super) assistant_slots:Mutex<HashMap<String,Arc<tokio::sync::Semaphore>>>,
}

#[derive(Default)]
pub(super) struct Live {
    pub(super) workers: HashMap<String, watch::Sender<Stop>>,
    worker_leases: HashMap<String, ActorLease>,
    models: HashMap<String, ModelConfig>,
    pub(super) questions: HashMap<String, Question>,
    pub(super) mcp_clients: HashMap<String, Arc<crate::mcp::Runtime>>,
}

pub(super) struct ParentState<'a> {
    execution: &'a Execution,
    id: String,
    live: Arc<Mutex<Live>>,
    writer: Arc<Mutex<()>>,
}

impl ParentState<'_> {
    pub(super) fn lock(&self) -> Result<LiveGuard<'_>, String> {
        let writer = self.writer.lock().map_err(|_| "子智能体注册表不可用")?;
        let state = self.live.lock().map_err(|_| "子智能体监督器不可用")?;
        Ok(LiveGuard { state, _writer: writer })
    }
}

impl Drop for ParentState<'_> {
    fn drop(&mut self) {
        // Idle polling of conversations without children must not grow the map.
        if let Ok(mut states) = self.execution.states.lock()
            && Arc::strong_count(&self.live) == 2
            && let Ok(live) = self.live.try_lock()
            && live.workers.is_empty() && live.worker_leases.is_empty() && live.models.is_empty()
            && live.questions.is_empty() && live.mcp_clients.is_empty()
        {
            states.remove(&self.id);
        }
    }
}

pub(super) struct LiveGuard<'a> {
    state: MutexGuard<'a, Live>,
    _writer: MutexGuard<'a, ()>,
}

impl Deref for LiveGuard<'_> {
    type Target = Live;
    fn deref(&self) -> &Self::Target { &self.state }
}

impl DerefMut for LiveGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target { &mut self.state }
}

pub(super) struct Question {
    pub(super) child: String,
    pub(super) target: Option<String>,
    pub(super) generation: String,
    pub(super) answer: oneshot::Sender<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stop {
    Continue,
    Master,
    User,
    Terminate,
    Shutdown,
}

impl Stop {
    pub(super) fn cancelled(self) -> bool { self != Self::Continue }
    pub(super) fn tool_result(self) -> &'static str {
        match self {
            Self::Master => "被主智能体取消",
            Self::User => "被用户取消",
            Self::Terminate => "工作进程在此工具结果回填前中断；执行结果未知，请核实实际状态。",
            Self::Shutdown => "系统关闭，工具结果未知，请核实实际状态。",
            Self::Continue => unreachable!(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Parent {
    pub workspace_id: String,
    pub root: PathBuf,
    pub conversation_id: String,
}

pub(crate) struct Create<'a> {
    pub model: &'a ModelConfig,
    pub access: ParentAccess,
    pub owner: &'a str,
    pub remote: Option<astrion_remote_device::session::Binding>,
    pub execution_root: Option<&'a Path>,
    pub reasoning_effort: Option<&'a str>,
    pub metadata: &'a Value,
    pub authorize_worktree: &'a dyn Fn(&Path, bool) -> Result<(), String>,
    pub args: &'a Value,
}

pub(super) fn storage(error: impl std::fmt::Display) -> String { format!("子智能体存储不可用：{error}") }

const SYSTEM_TEMPLATE: &str = include_str!("../../../prompts/sub_agent/system.txt");
const LEGACY_ENVIRONMENT: &str = "\n\n{execution_env_section}\n\n# 当前环境\n\n- 工作区路径: {workspace_path}\n- 系统: {system_info}\n- 当前时间: {current_time}\n\n现在开始执行任务。\n";
const CHILD_DETAILS: &str = "\n\n你的名称：";

fn render_environment(template: &str, root: &Path, access: Access, created_at: f64) -> String {
    let direct = matches!(access, Access::Full);
    let (environment, shell) = match (std::env::consts::OS, direct) {
        ("windows", true) => ("Windows 宿主机直接执行", "Windows cmd（dir、type、findstr）"),
        ("windows", false) => ("Windows 上的 WSL2 Linux 沙箱", "Linux bash；工作区内命令使用相对路径"),
        (_, true) => ("宿主机直接执行", "bash"),
        (_, false) => ("宿主机操作系统沙箱", "bash"),
    };
    let section = format!("## 执行环境\n\n- 运行环境：{environment}\n- 命令解释器：{shell}");
    let system = format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH);
    let time = Timestamp::from_second(created_at.floor() as i64)
        .unwrap_or(Timestamp::UNIX_EPOCH).to_zoned(TimeZone::system())
        .strftime("%Y-%m-%d %H:%M:%S %:z").to_string();
    template.replace("{execution_env_section}", &section)
        .replace("{system_info}", &system)
        .replace("{current_time}", &time)
        .replace("{workspace_path}", &root.display().to_string())
}

fn repair_legacy_template(context: &mut Context, root: &Path, record: &Value) {
    if !record["rust_owner"].is_string() { return; }
    let prompt = &mut context.document["messages"][0]["content"];
    let Some((template, details)) = prompt.as_str().and_then(|text| text.split_once(CHILD_DETAILS))
        else { return; };
    // Keep the saved instructions and appendices when filling the legacy environment fields.
    let Some(instructions) = template.strip_suffix(LEGACY_ENVIRONMENT) else { return; };
    let (Ok(access), Some(created_at)) = (Access::parse(&record["access_level"]), record["created_at"].as_f64())
        else { return; };
    let environment = render_environment(LEGACY_ENVIRONMENT, root, access, created_at);
    *prompt = json!(format!("{instructions}{environment}{CHILD_DETAILS}{details}"));
    context.rewrite_history = true;
}

#[cfg(test)]
#[path = "../../../test/2026-11-27_Rust子智能体环境/child_prompt_contract.rs"]
mod prompt_tests;

impl SubAgents {
    pub fn with_catalog(mut self, catalog: CatalogSource, fixed_model: Option<ModelConfig>) -> Self {
        self.execution = std::sync::Arc::new(Execution { catalog: Some(catalog), fixed_model, ..Execution::default() });
        self
    }

    pub(super) fn parent_state(&self, parent: &str) -> Result<ParentState<'_>, String> {
        let id = normalize_conversation(parent).ok_or("无效的父对话编号")?;
        let writer = self.registry.parent_lock(&id).map_err(storage)?;
        let live = self.execution.states.lock().map_err(|_| "子智能体监督器不可用")?
            .entry(id.clone()).or_default().clone();
        Ok(ParentState { execution: &self.execution, id, live, writer })
    }

    pub(crate) fn create(&self, parent: &Parent, request: Create<'_>) -> Result<Value, String> {
        let Create { model, access, owner, remote, execution_root, reasoning_effort, metadata, authorize_worktree, args } = request;
        let name = protocol::name(&args["name"])?;
        let summary = protocol::text(args, "summary")?;
        let task = protocol::text(args, "task")?;
        let intelligence = protocol::text(args, "intelligence")?;
        let deadline = protocol::timeout(args)?;
        let fixed_access = Access::parse(&args["access_level"])?;
        fixed_access.check_parent(access)?;
        let requested_tree = super::worktree::Request::parse(&args["worktree"], metadata, fixed_access, access)?;
        let mut prefs = self.preferences()?;
        let assistant=metadata["asta"]==true;
        if assistant {for level in ["low","medium","high"]{let key=format!("sub_agent_model_{level}");if metadata[&key].as_str().is_some_and(|value|!value.is_empty()){prefs[&key]=metadata[&key].clone();}}}
        let model = match intelligence {
            "same" => model.clone(),
            "high" | "medium" | "low" => {
                let key = prefs[format!("sub_agent_model_{intelligence}")].as_str().unwrap_or_default();
                self.resolve_with_fallback(key,reasoning_effort,&prefs)?
            }
            _ => return Err("intelligence必须选择same、high、medium或low。".into()),
        };
        let capacity = prefs["sub_agent_max_instances"].as_u64()
            .filter(|value| (1..=9_007_199_254_740_991).contains(value)).unwrap_or(20);
        // Remote disconnect takes the binding lock before enumerating parents.
        let binding_lock = remote.as_ref().map(|binding| self.registry.scope_lock(Scope::Remote(binding.id.clone())))
            .transpose().map_err(storage)?;
        let _binding = binding_lock.as_ref().map(|lock| lock.lock()).transpose().map_err(storage)?;
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let tree_lock = (remote.is_none() && matches!(requested_tree, super::worktree::Request::Create { .. }))
            .then(|| self.registry.scope_lock(Scope::Worktrees)).transpose().map_err(storage)?;
        let _tree = tree_lock.as_ref().map(|lock| lock.lock()).transpose().map_err(storage)?;
        let mut doc = self.registry.parent_document(&parent.conversation_id).map_err(storage)?;
        let records = if assistant {doc["tasks"].as_object().into_iter().flatten().filter(|(_,record)|record["conversation_id"]==parent.conversation_id).filter_map(|(id,row)|row.as_object().map(|row|(id.clone(),row.clone()))).collect()} else {matching(&doc,parent)};
        if !assistant && records.values().filter(|record| string(record, "status") != Some("terminated")).count() as u64 >= capacity {
            return Err(format!("当前对话未终结的子智能体已达上限（{capacity} 个）。"));
        }
        if find_name(&records, name).is_some() {
            return Err(format!("名称「{name}」已经使用；继续工作请发送消息。"));
        }
        let agent_id = self.registry.reserve_agent_id().map_err(storage)?;
        let working_base = if args["worktree"].is_null() {
            use crate::project_git::path_for_git;
            execution_root
                .filter(|root| path_for_git(root).starts_with(path_for_git(&parent.root)))
                .map(crate::worktree::native_execution_directory)
                .transpose()
                .map_err(storage)?
        } else { None };
        let task_id = message_id("sub");
        let dispatch = self.execution.actor_gate.work(parent, &task_id)?;
        let remote = remote.map(|binding| {
            let directory = match &args["working_dir"] {
                Value::Null => if matches!(fixed_access, Access::WorkDir) {
                    format!(".astrion/sub_agent_work/{task_id}")
                } else { ".".into() },
                Value::String(value) if !value.trim().is_empty() && value.trim() == value
                    && Path::new(value).components().all(|part| matches!(part, std::path::Component::Normal(_) | std::path::Component::CurDir)) => value.clone(),
                _ => return Err("远程子智能体工作目录必须是目标工作树内的相对路径。".to_owned()),
            };
            let tree = match &requested_tree {
                super::worktree::Request::Create { target, .. } => Some(serde_json::to_value(target).map_err(storage)?),
                _ => None,
            };
            if access.limited { return Err("只读和计划模式不能派发可写的远程子智能体。".to_owned()); }
            let remote = crate::runtime::remote_child::RemoteChild { parent:binding, directory, access:args["access_level"].as_str().unwrap().into(), tree };
            self.runtime.check_remote_child(parent, &remote)?;
            Ok(remote)
        }).transpose()?;
        let (binding, execution_root, created) = if remote.is_some() { (None, None, None) }
            else { requested_tree.prepare(parent, metadata, execution_root, authorize_worktree)? };
        let result = (|| {
            // Check before working_directory can create any component on disk.
            if remote.is_none() && !matches!(fixed_access, Access::Full) {
                let target = match args["working_dir"].as_str().filter(|s| !s.is_empty()) {
                    Some(s) => working_base.as_deref().unwrap_or(&parent.root).join(s),
                    None => parent.root.join(".astrion/sub_agent_work"),
                };
                if let Some(guard) = crate::process_runtime::data_guard::current() {
                    guard.check(&target).map_err(storage)?;
                    if let Some(root) = &execution_root { guard.check(root).map_err(storage)?; }
                }
            }
            let working = if remote.is_some() { parent.root.clone() }
                else { working_directory(&parent.root, working_base.as_deref(), &args["working_dir"], agent_id).map_err(storage)? };
            let execution = execution_root.as_deref().unwrap_or(&working);
            let access = args["access_level"].clone();
            let time = now();
            let base = render_environment(SYSTEM_TEMPLATE, &parent.root, fixed_access, time);
            let prompt = format!("{base}{CHILD_DETAILS}{name}\n默认工作目录：{}\n当前执行目录：{}\n\n[固定执行权限]\n{}。主智能体后续切换权限或执行环境不会改变你的档位。",
                working.display(), execution.display(), access.as_str().unwrap_or_default());
            let user = format!("任务：{summary}\n\n{task}\n\n默认工作目录：{}", working.display());
            let prompt = super::worktree::initial_prompt(prompt, binding.as_ref());
            let (prompt, user) = if let Some(remote) = &remote {
                let place = remote.display_path();
                let system = SYSTEM_TEMPLATE.replace("{execution_env_section}", "## 执行环境\n\n工具由绑定的目标设备执行。文件工具的相对路径从你的工作目录解析。`read_file` 也可以用 `/workspace/文件路径` 从绑定的工作树根读取。`working_dir_write` 只允许在自己的工作目录内写入。")
                    .replace("{workspace_path}", &place).replace("{system_info}", "远程目标设备")
                    .replace("{current_time}", &Timestamp::from_second(time as i64).unwrap_or(Timestamp::UNIX_EPOCH).to_zoned(TimeZone::system()).to_string());
                let prompt = format!("{system}\n\n你的名称：{name}\n远程目标：{} · {}\n工作目录（相对目标共享根）：{place}\n你的工具以该目标执行，父对话随后切换不会改变此绑定。",
                    remote.parent.target.device_name, remote.parent.target.name);
                (prompt, format!("任务：{summary}\n\n{task}\n\n远程工作目录：{place}"))
            } else { (prompt, user) };
            let initial = remote.is_none().then(|| super::compression::memory_message(&parent.root,self.registry.data_dir())).transpose().map_err(storage)?;
            let worktree_revision = super::worktree::revision(metadata);
            let mut record = json!({"task_id":task_id,"agent_id":agent_id,"name":name,"display_name":name,
                "summary":summary,"task":task,"conversation_id":parent.conversation_id,
                "access_level":access,"workspace_root":parent.root,"working_dir":working,"execution_root":execution_root,
                "worktree_revision":worktree_revision,"asta_schedule":metadata["asta_schedule"],"asta_owner":assistant,"browser_enabled":assistant&&args["browser_enabled"]==true,"rust_workspace_id":parent.workspace_id,
                "rust_scope_identity":identity(&parent.root, &working, execution).map_err(storage)?,"rust_owner":owner,
                "model_key":model.key(),"fallback_low_model":prefs["sub_agent_model_low"],"intelligence":intelligence,"reasoning_effort":reasoning_effort,"thinking_mode":"thinking",
                "cost_tracking_version":1,
                "status":"idle","round_id":0,"created_at":time,"updated_at":time,"pending_work":[],"work_paused":false,
                "compress_threshold_tokens":prefs["sub_agent_compress_threshold_tokens"].as_u64().unwrap_or(250_000)});
            if let Some(binding) = binding { record["rust_worktree"] = binding; }
            if let Some(remote) = remote {
                record["rust_remote"] = json!(remote);
                record["rust_remote_workspace_id"] = json!(parent.workspace_id);
            }
            ChildScope::bind(object(&record)?, &parent.workspace_id, &parent.root, self.registry.data_dir())?;
            let input = queue(&mut record, &user, deadline)?;
            if assistant && metadata["asta_schedule"].is_object() {
                input["asta_plan_input"] = json!(true);
            }
            let mut context = Context::new(&record, &format!("{prompt}\n\n{}",crate::message_origin::RULES));
            if let Some(row) = initial { context.document["messages"].as_array_mut().unwrap().push(row); }
            doc["tasks"][&task_id] = record;
            sync_instance(&mut doc, &parent.conversation_id, &task_id)?;
            if assistant && let Some(plan) = metadata["asta_schedule"]["schedule_id"].as_str() {
                doc["states"][&parent.conversation_id]["plan_children"][plan] = json!(task_id);
            }
            self.launch_with_context(&mut live, &mut doc, parent, &task_id, Some((context, model, dispatch)))?;
            let mut result = protocol::public_record(object(&doc["tasks"][&task_id])?);
            result["success"] = json!(true);
            result["message"] = json!(format!("子智能体「{name}」已在后台开始工作，结束本轮后会自动通知。"));
            Ok(result)
        })();
        result.map_err(|error| super::worktree::failed_creation(parent, created.as_ref(), error))
    }

    pub(crate) fn status(&self, parent: &Parent, arguments: &Value) -> Result<Value, String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let _live = state.lock()?;
        let doc = self.registry.parent_document(&parent.conversation_id).map_err(storage)?;
        let records = matching(&doc, parent);
        let project = |record: &Record| {
            let mut projection = protocol::public_record(record);
            if running(record) {
                let id = string(record, "task_id").unwrap_or_default();
                if !_live.workers.contains_key(id) { projection["status"] = json!("idle"); }
            }
            projection["found"] = json!(true);
            projection
        };
        let results = match arguments.get("names") {
            None => records.values().map(project).collect::<Vec<_>>(),
            Some(names) => names.as_array().filter(|names| !names.is_empty())
                .ok_or("names传入时必须为非空名称列表；省略可查询全部子智能体。")?
                .iter().map(|raw| match protocol::name(raw).and_then(|name| {
                    let id = find_name(&records, name).ok_or_else(|| format!("当前对话不存在子智能体「{name}」。"))?;
                    Ok(project(&records[id]))
                }) {
                    Ok(record) => record,
                    Err(error) => json!({"found":false,"name":raw,"error":error}),
                }).collect(),
        };
        Ok(json!({"success":true,"results":results}))
    }

    pub(crate) fn cancel_schedule(&self,parent:&Parent,name:&str,run:&str)->Result<(),String>{
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc=self.registry.parent_document(&parent.conversation_id).map_err(storage)?;
        let records=matching(&doc,parent);
        let Some(id)=find_name(&records,name)else{return Ok(());};
        let record=&records[id];
        if record.get("asta_owner")!=Some(&Value::Bool(true)) || record["asta_schedule"]["run_id"]!=run || record["status"]=="terminated" {return Ok(());}
        if record["asta_schedule"]["result"].is_object() { return Ok(()); }
        let actual=assistant_parent(&doc["tasks"][id],parent)?;
        let _gate=self.execution.actor_gate.work(&actual,id)?;
        let row=&mut doc["tasks"][id];
        row["pending_work"]=json!([]);row["work_paused"]=json!(true);row["waiting_for_slot"]=json!(false);
        row["updated_at"]=json!(now());
        if !live.workers.contains_key(id){row["status"]=json!("idle");row["end_reason"]=json!("stopped");}
        sync_instance(&mut doc,&parent.conversation_id,id)?;
        self.registry.store(&doc, Some(id)).map_err(storage)?;
        if let Some(worker)=live.workers.get_mut(id){worker.send_replace(Stop::Master);}
        Ok(())
    }

    pub(crate) fn send(&self,parent:&Parent,args:&Value)->Result<Value,String>{self.send_with_schedule(parent,args,None)}
    pub(crate) fn send_schedule(&self,parent:&Parent,args:&Value,schedule:&Value)->Result<Value,String>{self.send_with_schedule(parent,args,Some(schedule))}
    fn send_with_schedule(&self, parent: &Parent, args: &Value, schedule:Option<&Value>) -> Result<Value, String> {
        let name = protocol::name(&args["name"])?;
        let text = protocol::text(args, "message")?;
        let budget = protocol::timeout(args)?;
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc = self.registry.parent_document(&parent.conversation_id).map_err(storage)?;
        let records = matching(&doc, parent);
        let id = find_name(&records, name).ok_or_else(|| format!("当前对话不存在子智能体「{name}」。"))?;
        let record = &mut doc["tasks"][id];
        let canonical_name = record["name"].clone();
        if let Some(schedule)=schedule {
            if record["asta_owner"]!=true{return Err("Plan child is not owned by Asta".into());}
            if record["asta_schedule"]["run_id"]==schedule["run_id"] {return Ok(json!({"success":true,"duplicate":true}));}
            if running(object(record)?){return Err(super::PLAN_CHILD_BUSY.into());}
        }
        let _dispatch = self.check_resumable(&live, parent, id, record)?;
        let input = queue(record, text, budget)?;
        if let Some(schedule) = schedule {
            input["asta_plan_input"] = json!(true);
            record["asta_schedule"] = schedule.clone();
            if let Some(plan) = schedule["schedule_id"].as_str() {
                doc["states"][&parent.conversation_id]["plan_children"][plan] = json!(id);
            }
        }
        self.registry.store(&doc, Some(id)).map_err(storage)?;
        self.launch_locked(&mut live, &mut doc, parent, id)?;
        Ok(json!({"success":true,"name":canonical_name,"message":"消息已接收；本轮结束后会自动通知。"}))
    }

    pub(crate) fn stop_named(&self, parent: &Parent, args: &Value, terminate: bool) -> Result<Value, String> {
        let name = protocol::name(&args["name"])?;
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc = self.registry.parent_document(&parent.conversation_id).map_err(storage)?;
        let records = matching(&doc, parent);
        let id = find_name(&records, name).ok_or_else(|| format!("当前对话不存在子智能体「{name}」。"))?;
        self.stop_locked(&mut live, &mut doc, parent, id, if terminate { Stop::Terminate } else { Stop::Master })
            .map(|mut value| { value.as_object_mut().unwrap().shift_remove("task_id"); value })
    }

    pub(crate) fn remote_targets(&self) -> Result<Vec<astrion_remote_device::session::Binding>, String> {
        let doc = self.registry.document().map_err(storage)?;
        let mut seen = HashSet::new();
        Ok(doc["tasks"].as_object().into_iter().flat_map(Map::values)
            .filter(|row| row["status"] != "terminated")
            .filter_map(|row| serde_json::from_value::<astrion_remote_device::session::Binding>(row["rust_remote"]["parent"].clone()).ok())
            .filter(|binding| seen.insert(binding.id.clone())).collect())
    }

    pub(crate) fn stop_remote_children(&self, binding_id: &str, terminate: bool) -> Result<(), String> {
        let binding = self.registry.scope_lock(Scope::Remote(binding_id.into())).map_err(storage)?;
        let _binding = binding.lock().map_err(storage)?;
        let matches = |row: &Value| row["rust_remote"]["parent"]["id"] == binding_id && row["status"] != "terminated";
        let snapshot = self.registry.document().map_err(storage)?;
        let parents = snapshot["tasks"].as_object().into_iter().flat_map(Map::values)
            .filter(|row| matches(row)).filter_map(|row| row["conversation_id"].as_str()).collect::<HashSet<_>>();
        for conversation in parents {
            let state = self.parent_state(conversation)?;
            let mut live = state.lock()?;
            let mut doc = self.registry.parent_document(conversation).map_err(storage)?;
            let targets = doc["tasks"].as_object().into_iter().flatten().filter_map(|(id, row)| {
                if !matches(row) { return None; }
                let parent = Parent { workspace_id:row["rust_remote_workspace_id"].as_str()?.into(),
                    root:PathBuf::from(row["workspace_root"].as_str()?), conversation_id:conversation.into() };
                Some((id.to_owned(), parent, row["status"] == "running"))
            }).collect::<Vec<_>>();
            for (id, parent, running) in targets {
                if terminate || running {
                    self.stop_locked(&mut live, &mut doc, &parent, &id, if terminate { Stop::Terminate } else { Stop::User })?;
                } else if let Ok(child) = serde_json::from_value(doc["tasks"][&id]["rust_remote"].clone()) {
                    self.runtime.release_remote_child(&child, &id);
                }
            }
        }
        Ok(())
    }

    pub(super) fn stop_task(&self, parent: &Parent, id: &str, terminate: bool) -> Result<Value, String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc = self.registry.task_document(&parent.conversation_id, id).map_err(storage)?;
        self.stop_locked(&mut live, &mut doc, parent, id, if terminate { Stop::Terminate } else { Stop::User })
    }

    /// Asta owns one parent conversation across multiple explicitly chosen workspaces.
    pub(crate) fn stop_assistant_children(&self, parent: &Parent) -> Result<usize, String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc=self.registry.parent_document(&parent.conversation_id).map_err(storage)?;
        let rows=doc["tasks"].as_object().ok_or("Invalid child registry")?.clone();
        let mut count=0;
        for (id,row) in rows {
            if row["conversation_id"]!=parent.conversation_id || !row.as_object().is_some_and(running){continue;}
            let root=row["workspace_root"].as_str().map(PathBuf::from).ok_or("Missing child workspace")?;
            let workspace_id=row["rust_workspace_id"].as_str().unwrap_or(&parent.workspace_id).to_owned();
            let target=Parent{workspace_id,root,conversation_id:parent.conversation_id.clone()};
            self.stop_locked(&mut live,&mut doc,&target,&id,Stop::User)?;
            count+=1;
        }
        Ok(count)
    }

    pub(super) fn stop_all(&self, parent: &Parent, terminate: bool) -> Result<usize, String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc = self.registry.parent_document(&parent.conversation_id).map_err(storage)?;
        let mut count = 0;
        for (id, record) in matching(&doc, parent) {
            if (terminate && !matches!(string(&record, "status"), Some("terminated" | "failed")))
                || (!terminate && running(&record)) {
                self.stop_locked(&mut live, &mut doc, parent, &id, if terminate { Stop::Terminate } else { Stop::User })?;
                count += 1;
            }
        }
        Ok(count)
    }

    fn stop_locked(&self, live: &mut Live, doc: &mut ParentDocument, parent: &Parent, id: &str, stop: Stop) -> Result<Value, String> {
        let actual=assistant_parent(&doc["tasks"][id],parent)?;
        let parent=&actual;
        let _stop = self.execution.actor_gate.work(parent, id)?;
        let record = doc["tasks"].get(id).and_then(Value::as_object)
            .filter(|record| record_belongs(record, parent)).ok_or("子智能体任务不存在。")?;
        let name = string(record, "name").unwrap_or_default().to_owned();
        if string(record, "status") == Some("terminated") {
            if stop != Stop::Terminate { return Err("该子智能体已终结。".into()); }
            return Ok(json!({"success":true,"task_id":id,"name":name,"status":"terminated"}));
        }
        if stop != Stop::Terminate && !running(record) {
            return Err("子智能体未在运行。".into());
        }
        let active = live.workers.get(id);
        let pending_stop = active.is_some_and(|worker| worker.borrow().cancelled());
        if pending_stop && stop != Stop::Terminate {
            return Ok(json!({"success":true,"task_id":id,"name":name,"status":"idle"}));
        }
        let row = &mut doc["tasks"][id];
        row["work_paused"] = json!(true);
        row["updated_at"] = json!(now());
        if stop == Stop::Terminate {
            row["status"] = json!("terminated");
            row["end_reason"] = json!("terminated");
            row["pending_work"] = json!([]);
        } else if active.is_none() {
            row["status"] = json!("idle");
            row["end_reason"] = json!("stopped");
            if stop == Stop::User {
                let report = message_id("msg");
                let anchor = row["rust_current_work_id"].as_str().map(str::to_owned);
                remember_report(row, anchor.as_deref(), &report);
                push_stop_notice(doc, parent, &name, &report)?;
            }
        }
        sync_instance(doc, &parent.conversation_id, id)?;
        self.registry.store(doc, Some(id)).map_err(storage)?;
        if let Some(worker) = active { worker.send_replace(stop); }
        if active.is_none() && let Ok(child) = serde_json::from_value(doc["tasks"][id]["rust_remote"].clone()) {
            self.runtime.release_remote_child(&child, id);
        }
        if stop == Stop::Terminate {
            if active.is_none() {
                self.retire_child_processes(parent, id, _stop);
            }
            live.models.remove(id);
            if let Some(manager) = live.mcp_clients.remove(id)
                && let Ok(handle) = Handle::try_current()
            {
                handle.spawn(async move { manager.close().await });
            }
        }
        Ok(json!({"success":true,"task_id":id,"name":name,"status":if stop == Stop::Terminate {"terminated"} else {"idle"}}))
    }

    /// Restart recovery only runs on the authenticated conversation activation path.
    pub fn activate(&self, workspace: &RegisteredWorkspace, parent: &str) -> io::Result<()> {
        let parent = self.verified_parent(workspace, parent).map_err(io::Error::other)?;
        let state = self.parent_state(&parent.conversation_id).map_err(io::Error::other)?;
        let mut live = state.lock().map_err(io::Error::other)?;
        let mut doc = self.registry.parent_document(&parent.conversation_id)?;
        for (id, record) in matching(&doc, &parent) {
            if live.workers.contains_key(&id) || string(&record, "status") == Some("terminated") { continue; }
            if let Err(error) = self.launch_locked(&mut live, &mut doc, &parent, &id) {
                eprintln!("Child activation {id}: {error}");
            }
        }
        Ok(())
    }

    pub(super) fn verified_parent(&self, workspace: &RegisteredWorkspace, parent: &str) -> Result<Parent, super::RouteError> {
        let parent = normalize_conversation(parent).ok_or_else(super::RouteError::parent_missing)?;
        let root = self.check_workspace(workspace)?;
        let nav = self.runtime.navigation_session(&workspace.id, &parent).map_err(super::RouteError::storage)?;
        if nav.is_none() { return Err(super::RouteError::parent_missing()); }
        Ok(Parent { workspace_id: workspace.id.clone(), root, conversation_id: parent })
    }

    pub(super) fn launch_locked(&self, live: &mut Live, doc: &mut ParentDocument, parent: &Parent, id: &str) -> Result<(), String> {
        self.launch_with_context(live, doc, parent, id, None)
    }

    fn launch_with_context(&self, live: &mut Live, doc: &mut ParentDocument, parent: &Parent, id: &str,
        initial: Option<(Context, ModelConfig, ActorLease)>) -> Result<(), String> {
        let actual=assistant_parent(&doc["tasks"][id],parent)?;
        let parent=&actual;
        if self.execution.shutting_down.load(Ordering::Acquire) || live.workers.contains_key(id) {
            if let Some((mut context, model, _)) = initial {
                self.registry.store_with_context(doc, &mut context).map_err(storage)?;
                live.models.insert(id.into(), model);
            }
            return Ok(());
        }
        let record = doc["tasks"][id].clone();
        let fields = object(&record)?;
        if record["status"] == "terminated" { return Ok(()); }
        let queued = record["pending_work"].as_array().is_some_and(|queue| !queue.is_empty());
        let resume_waiting = record["asta_owner"] == true && record["waiting_for_slot"] == true && record["work_paused"] != true;
        let start = record["work_paused"] != true && (queued || resume_waiting);
        let interrupted = running(fields);
        if !start && !interrupted { return Ok(()); }
        let (mut context, lease, initial_model) = if let Some((context, model, lease)) = initial {
            (context, lease, Some(model))
        } else {
            (Context::load(&self.registry, id)?, self.execution.actor_gate.work(parent, id)?, None)
        };
        context.threshold = record["compress_threshold_tokens"].as_u64().filter(|v| *v > 0).unwrap_or(250_000);
        if interrupted { context.complete_missing(Stop::Terminate); }
        if !start {
            context.set_status("idle", "interrupted");
            let record = &mut doc["tasks"][id];
            record["status"] = json!("idle");
            record["end_reason"] = json!("interrupted");
            record["updated_at"] = json!(now());
            sync_instance(doc, &parent.conversation_id, id)?;
            return self.registry.store_with_context(doc, &mut context).map_err(storage);
        }
        let handle = Handle::try_current().map_err(|_| "无法启动子智能体执行器。")?;
        let scope = match if record["rust_remote"].is_object() { None }
            else { self.apply_parent_worktree(parent, &mut doc["tasks"][id], &mut context)? } {
            Some(scope) => scope,
            None => ChildScope::bind(fields, &parent.workspace_id, &parent.root, self.registry.data_dir())?,
        };
        repair_legacy_template(&mut context, &parent.root, &record);
        let model = match &initial_model {
            Some(model) => model.clone(),
            None => self.model(live, id, &record)?,
        }.with_session(id, false);
        doc["tasks"][id]["model_key"]=json!(model.key());
        live.models.insert(id.into(),model.clone());
        let (timeout, checkpoints) = if resume_waiting { (None, Vec::new()) } else { consume_work(&mut doc["tasks"][id], &mut context, true)? };
        if record["asta_owner"] == true {
            // The registry owns this identity across restarts, compaction and follow-ups.
            let plan_child = record["asta_schedule"].is_object();
            context.document["asta_plan_child"] = json!(plan_child);
            doc["tasks"][id]["waiting_for_slot"] = json!(!plan_child);
        }
        sync_instance(doc, &parent.conversation_id, id)?;
        self.registry.store_consumed_work(doc, &mut context, parent, &checkpoints).map_err(storage)?;
        if let Some(model) = initial_model { live.models.insert(id.into(), model); }
        let (sender, receiver) = watch::channel(Stop::Continue);
        live.workers.insert(id.into(), sender);
        live.worker_leases.insert(id.into(), lease);
        let app = self.clone();
        let id = id.to_owned();
        let parent = parent.clone();
        handle.spawn(async move { worker::supervise(app, parent, id, receiver, scope, context, model, timeout).await; });
        Ok(())
    }

    pub(super) fn check_resumable(&self, live: &Live, parent: &Parent, id: &str, record: &Value) -> Result<ActorLease, String> {
        let actual=assistant_parent(record,parent)?;
        let parent=&actual;
        let lease = self.execution.actor_gate.work(parent, id)?;
        if record["status"] == "terminated" { return Err("该子智能体已终结，不能继续激活。".into()); }
        if let Some(value) = record.get("rust_remote") {
            let child = serde_json::from_value(value.clone()).map_err(storage)?;
            self.runtime.check_remote_child(parent, &child)?;
        }
        if !live.workers.contains_key(id) {
            let mut context = Context::load(&self.registry, id)?;
            if record["rust_remote"].is_object() || self.apply_parent_worktree(parent, &mut record.clone(), &mut context)?.is_none() {
                ChildScope::bind(object(record)?, &parent.workspace_id, &parent.root, self.registry.data_dir())?;
            }
            self.model(live, id, record)?;
        }
        Ok(lease)
    }

    pub(super) fn model(&self, live: &Live, id: &str, record: &Value) -> Result<ModelConfig, String> {
        if let Some(model) = live.models.get(id) { return Ok(model.clone()); }
        let key = record["model_key"].as_str().ok_or("原模型不可用。")?;
        self.resolve_with_fallback(key, record["reasoning_effort"].as_str(),&self.preferences()?)
    }

    fn resolve_with_fallback(&self,key:&str,reasoning:Option<&str>,prefs:&Value)->Result<ModelConfig,String>{
        let default=self.execution.catalog.as_ref().and_then(|source|source.load().default_key().map(str::to_owned));
        let mut error="No child model is available".to_owned();
        for key in [Some(key),prefs["sub_agent_model_low"].as_str(),default.as_deref()].into_iter().flatten().filter(|key|!key.is_empty()){
            match self.resolve_model(key,reasoning){Ok(model)=>return Ok(model),Err(reason)=>error=reason}
        }
        Err(error)
    }

    pub(super) fn fallback_model(&self, parent:&Parent, id:&str, attempted:&HashSet<String>) -> Result<Option<ModelConfig>,String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc=self.registry.task_document(&parent.conversation_id, id).map_err(storage)?;
        let record=doc["tasks"][id].clone();
        let prefs=self.preferences()?;
        let catalog=self.execution.catalog.as_ref().map(CatalogSource::load);
        let low=record["fallback_low_model"].as_str().filter(|key|!key.is_empty()).or_else(||prefs["sub_agent_model_low"].as_str());
        for key in [low,catalog.as_ref().and_then(|catalog|catalog.default_key())].into_iter().flatten().filter(|key|!key.is_empty()) {
            if !attempted.contains(key) && let Ok(model)=self.resolve_model(key,record["reasoning_effort"].as_str()) {
                doc["tasks"][id]["model_key"]=json!(model.key());self.registry.store(&doc, Some(id)).map_err(storage)?;live.models.insert(id.into(),model.clone());return Ok(Some(model));
            }
        }
        Ok(None)
    }

    pub(super) fn assistant_slots(&self,conversation:&str)->Result<Arc<tokio::sync::Semaphore>,String>{
        let mut slots=self.execution.assistant_slots.lock().map_err(storage)?;
        Ok(slots.entry(conversation.into()).or_insert_with(||Arc::new(tokio::sync::Semaphore::new(50))).clone())
    }

    pub(super) fn assistant_slot_acquired(&self,parent:&Parent,id:&str,context:&mut Context)->Result<Option<Instant>,String>{
        let state = self.parent_state(&parent.conversation_id)?;
        let live = state.lock()?;
        if live.workers.get(id).is_none_or(|worker|worker.borrow().cancelled()){return Err("子智能体已停止。".into());}
        let mut doc=self.registry.task_document(&parent.conversation_id, id).map_err(storage)?;
        let record=&mut doc["tasks"][id];
        record["waiting_for_slot"]=json!(false);
        record["updated_at"]=json!(now());
        let timeout=record["timeout_seconds"].as_u64().and_then(|seconds|Instant::now().checked_add(Duration::from_secs(seconds)));
        sync_instance(&mut doc,&parent.conversation_id,id)?;
        self.registry.store_with_context(&doc,context).map_err(storage)?;
        Ok(timeout)
    }

    fn resolve_model(&self, key: &str, reasoning: Option<&str>) -> Result<ModelConfig, String> {
        if let Some(model) = self.execution.fixed_model.as_ref().filter(|model| model.key() == key) {
            return Ok(model.clone());
        }
        let catalog = self.execution.catalog.as_ref().ok_or("原模型不可用。")?.load();
        ModelConfig::from_catalog(catalog.select_for_turn(Some(key), true, reasoning)?)
    }

    fn preferences(&self) -> Result<Value, String> {
        let data = self.execution.catalog.as_ref().map_or(self.registry.data_dir(), CatalogSource::host_data_dir);
        match std::fs::read(data.join("personalization.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(storage),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(json!({})),
            Err(error) => Err(storage(error)),
        }
    }

    pub(super) fn consume_guidance(&self, parent: &Parent, id: &str, context: &mut Context) -> Result<(), String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let live = state.lock()?;
        if live.workers.get(id).is_none_or(|worker| worker.borrow().cancelled()) { return Ok(()); }
        let mut doc = self.registry.task_document(&parent.conversation_id, id).map_err(storage)?;
        let record = &mut doc["tasks"][id];
        if record["work_paused"] == true || !record["pending_work"].as_array().is_some_and(|queue| !queue.is_empty()) { return Ok(()); }
        let mut next = context.clone();
        let (_, checkpoints) = consume_work(record, &mut next, false)?;
        sync_instance(&mut doc, &parent.conversation_id, id)?;
        self.registry.store_consumed_work(&doc, &mut next, parent, &checkpoints).map_err(storage)?;
        *context = next;
        Ok(())
    }

    pub(super) fn finish(&self, parent: &Parent, id: &str, context: &mut Context, result: worker::End) -> Result<(), String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let mut live = state.lock()?;
        let mut doc = self.registry.task_document(&parent.conversation_id, id).map_err(storage)?;
        let Some(worker) = live.workers.get(id) else { return Ok(()); };
        let stop = *worker.borrow();
        let natural_answer = match &result {
            worker::End::Completed(text) if stop == Stop::Continue && !text.trim().is_empty() => {
                context.pending_answer_question.as_ref().filter(|(key, generation)| {
                    live.questions.get(key).is_some_and(|question| {
                        question.target.as_deref() == Some(id) && question.generation == *generation
                    })
                }).map(|(key, _)| (key.clone(), text.trim().to_owned()))
            }
            _ => None,
        };
        let record = &mut doc["tasks"][id];
        let name = record["name"].as_str().unwrap_or_default().to_owned();
        let terminated = record["status"] == "terminated" || stop == Stop::Terminate;
        let (reason, content, notify) = match (stop, result) {
            (Stop::Continue, worker::End::Completed(text)) => {
                let text = if text.trim().is_empty() { "本轮已结束，模型未返回正文。".into() } else { text };
                ("completed", Some(text), true)
            }
            (Stop::Continue, worker::End::Timeout) => ("timeout", Some("本轮时间预算已到期。".into()), true),
            (Stop::Continue, worker::End::Failed(error)) => ("error", Some(error), true),
            (Stop::Terminate, _) => ("terminated", None, false),
            (Stop::Shutdown, _) => ("interrupted", None, false),
            (source, _) => ("stopped", None, source == Stop::User),
        };
        if stop.cancelled() { context.complete_missing(stop); }
        else if reason == "error" { context.complete_missing(Stop::Terminate); }
        let status = if terminated { "terminated" } else { "idle" };
        context.set_status(status, reason);
        record["status"] = json!(status);
        record["waiting_for_slot"] = json!(false);
        record["end_reason"] = json!(reason);
        record["updated_at"] = json!(now());
        let stopped_output = (reason == "stopped").then(|| {
            format!("{}，本轮已停止；保留上下文，可发送消息继续。", stop.tool_result())
        });
        let output = content.as_deref().or(stopped_output.as_deref()).map(|text| context.final_output(text));
        // A normal follow-up keeps the instance exemption, but must neither
        // overwrite the plan result nor produce another scheduled report.
        let scheduled = record["asta_schedule"].is_object() && record["asta_plan_round"] != false;
        if scheduled {
            record["asta_schedule"]["result"] = json!({"end_reason":reason,"final_result":content});
        }
        if let Some(text) = content.as_deref() {
            record["final_result"] = json!(text);
            if notify && !text.trim().is_empty() {
                let schedule = &record["asta_schedule"];
                let text = if scheduled {
                    let instruction = crate::schedules::asta_completion_notification_instruction(schedule);
                    format!("<asta_schedule schedule_id=\"{}\" run_id=\"{}\">\n{instruction}原始指令：\n{}\n\n执行报告：\n{text}\n</asta_schedule>",
                        schedule["schedule_id"].as_str().unwrap_or_default(),
                        schedule["run_id"].as_str().unwrap_or_default(),
                        schedule["message"].as_str().unwrap_or_default())
                } else {
                    text.to_owned()
                };
                let report = message_id(if scheduled { crate::runtime::asta::time_notice::PLAN_REPORT } else { "msg" });
                remember_report(record, context.work_anchor(), &report);
                push_notice(&mut doc, parent, notice(NoticeType::Output, &name, None, &report, text.trim()))?;
            }
        } else if notify {
            let report = message_id("msg");
            remember_report(record, context.work_anchor(), &report);
            push_stop_notice(&mut doc, parent, &name, &report)?;
        }
        sync_instance(&mut doc, &parent.conversation_id, id)?;
        self.registry.store_checkpoint(
            &doc, context, output.as_ref().map(|(event, output)| (event, output)),
        ).map_err(storage)?;
        if let Some((key, text)) = natural_answer
            && let Some(question) = live.questions.remove(&key)
        {
            let _ = question.answer.send(text);
        }
        live.workers.remove(id);
        let _completed_lease = live.worker_leases.remove(id);
        live.questions.retain(|_, question| question.child != id && (!terminated || question.target.as_deref() != Some(id)));
        if !terminated { self.launch_locked(&mut live, &mut doc, parent, id)?; }
        Ok(())
    }

    pub(super) fn fail_worker(&self, parent: &Parent, id: &str) {
        if let Ok(state) = self.parent_state(&parent.conversation_id) && let Ok(mut live) = state.lock() {
            live.workers.remove(id);
            live.worker_leases.remove(id);
            live.questions.retain(|_, question| question.child != id);
        }
    }
}

pub(super) fn object(value: &Value) -> Result<&Record, String> { value.as_object().ok_or_else(|| "无效的子智能体状态。".into()) }

pub(super) fn matching(doc: &Value, parent: &Parent) -> Records {
    doc["tasks"].as_object().into_iter().flat_map(|tasks| tasks.iter()).filter_map(|(id, value)| {
        let record = value.as_object()?;
        (super::valid_task_id(id) && string(record, "task_id") == Some(id) && (record_belongs(record, parent) || doc["states"][&parent.conversation_id]["asta_owner"]==true && record.get("asta_owner")==Some(&Value::Bool(true)) && string(record,"conversation_id")==Some(parent.conversation_id.as_str()))).then(|| (id.clone(), record.clone()))
    }).collect()
}

pub(super) fn record_belongs(record: &Record, parent: &Parent) -> bool {
    owns_path(record, &parent.root) && string(record, "conversation_id").and_then(normalize_conversation).as_deref() == Some(&parent.conversation_id)
}

pub(super) fn find_name<'a>(records: &'a Records, name: &str) -> Option<&'a str> {
    let folded = protocol::casefold(name);
    records.iter().find(|(_, record)| string(record, "name").is_some_and(|candidate| protocol::casefold(candidate) == folded)).map(|(id, _)| id.as_str())
}

pub(super) fn queue<'a>(record: &'a mut Value, message: &str, timeout: Option<u64>) -> Result<&'a mut Value, String> {
    if record["pending_work"].is_null() { record["pending_work"] = json!([]); }
    record["work_paused"] = json!(false);
    let pending = record["pending_work"].as_array_mut().ok_or("无效的待处理子智能体消息。")?;
    pending.push(json!({"message":message,"timeout":timeout,"rust_work_id":message_id("child_work")}));
    Ok(pending.last_mut().expect("queued child work"))
}

pub(super) fn consume_work(record: &mut Value, context: &mut Context, new_round: bool) -> Result<(Option<Instant>, Vec<Checkpoint>), String> {
    let work = std::mem::replace(&mut record["pending_work"], json!([]));
    let work = work.as_array().ok_or("无效的待处理子智能体消息。")?;
    let mut deadline = None;
    if new_round {
        let id = record["round_id"].as_u64().unwrap_or_default().saturating_add(1);
        let timeout = work.first().and_then(|entry| entry["timeout"].as_u64());
        record["round_id"] = json!(id);
        if record["asta_schedule"].is_object() {
            record["asta_plan_round"] = json!(work.iter().any(|input| input["asta_plan_input"] == true));
        }
        record["timeout_seconds"] = json!(timeout);
        record["status"] = json!("running");
        record["end_reason"] = Value::Null;
        context.start(id);
        deadline = timeout.and_then(|seconds| Instant::now().checked_add(Duration::from_secs(seconds)));
    }
    let root = record["execution_root"].as_str().or_else(|| record["working_dir"].as_str())
        .ok_or("子智能体执行目录无效。")?;
    let mut checkpoints = Vec::new();
    for entry in work {
        checkpoints.extend(context.append_work(entry, root)?);
    }
    record["rust_current_work_id"] = json!(context.work_anchor());
    record["updated_at"] = json!(now());
    Ok((deadline, checkpoints))
}

pub(super) fn sync_instance(doc: &mut Value, parent: &str, id: &str) -> Result<(), String> {
    let record = &doc["tasks"][id];
    let row = json!({"agent_id":record["agent_id"],"display_name":record["name"],"task_id":id,
        "status":record["status"],"summary":record["summary"],"created_at":record["created_at"],
        "last_output":record["final_result"].as_str().unwrap_or_default().chars().take(500).collect::<String>()});
    let assistant=record["asta_owner"]==true;
    let state = &mut doc["states"][parent];
    if state.is_null() { *state = json!({"conversation_id":parent,"agents":[],"pending_master_messages":[]}); }
    if assistant{state["asta_owner"]=json!(true);}
    if state["agents"].is_null() { state["agents"] = json!([]); }
    let agents = state["agents"].as_array_mut().ok_or("无效的子智能体协作状态。")?;
    if let Some(agent) = agents.iter_mut().find(|agent| agent["task_id"] == id) {
        *agent = row;
    } else if row["agent_id"].is_u64() {
        agents.push(row);
    }
    Ok(())
}

fn push_stop_notice(doc: &mut Value, parent: &Parent, name: &str, report: &str) -> Result<(), String> {
    push_notice(doc, parent, notice(NoticeType::Stopped, name, None, report, &format!("[子智能体 {name} 本轮已停止]")))
}

pub(super) fn push_notice(doc: &mut Value, parent: &Parent, text: String) -> Result<(), String> {
    let state = &mut doc["states"][&parent.conversation_id];
    if state.is_null() { *state = json!({"conversation_id":parent.conversation_id,"agents":[],"pending_master_messages":[]}); }
    if state["asta_owner"]!=true && state["rust_workspace_root"].as_str().is_some_and(|root| !super::same_path(Path::new(root), &parent.root)) {
        return Err("重复的主对话 ID 无法共享子智能体消息队列。".into());
    }
    if state["asta_owner"]!=true{state["rust_workspace_root"] = json!(parent.root);}
    if state["pending_master_messages"].is_null() { state["pending_master_messages"] = json!([]); }
    state["pending_master_messages"].as_array_mut().ok_or("无效的子智能体消息队列。")?.push(json!(text));
    Ok(())
}

pub(super) fn now() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64() }

fn assistant_parent(record:&Value,fallback:&Parent)->Result<Parent,String>{
    if record["asta_owner"]!=true{return Ok(fallback.clone());}
    if record["conversation_id"]!=fallback.conversation_id{return Err("Child belongs to another assistant".into());}
    Ok(Parent{workspace_id:record["rust_workspace_id"].as_str().ok_or("Missing child workspace identity")?.into(),
        root:PathBuf::from(record["workspace_root"].as_str().ok_or("Missing child workspace root")?),conversation_id:fallback.conversation_id.clone()})
}

#[cfg(test)]
#[path="../../../test/2026-12-09_Asta/children.rs"]
mod assistant_tests;
