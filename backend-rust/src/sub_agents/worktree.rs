use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{
    approval::ExecutionMode,
    conversation_db::Database,
    worktree::{Binding, Target, Worktree, tools},
};

use super::{
    SubAgents,
    execution::{Parent, object, record_belongs, storage, sync_instance},
    scope::{Access, ChildScope, ParentAccess, identity},
    worker::Context,
};

const UNAVAILABLE: &str = "子智能体的工作树绑定不可用，请核实原目录和 Git 登记。";

type Authorize<'a> = &'a dyn Fn(&Path, bool) -> Result<(), String>;
pub(super) type Prepared = (Option<Value>, Option<PathBuf>, Option<Binding>);

pub(super) enum Request {
    Legacy,
    Follow {
        explicit: bool,
        can_switch: bool,
        direct: bool,
    },
    Create {
        target: Target,
        direct: bool,
    },
}

impl Request {
    pub(super) fn parse(
        raw: &Value,
        metadata: &Value,
        access: Access,
        parent: ParentAccess,
    ) -> Result<Self, String> {
        let enabled = metadata["git_worktree_enabled"] == true;
        let supported = access.supports_worktree();
        let direct = matches!(access, Access::Full);
        if raw.is_null() {
            return Ok(if enabled && supported {
                Self::Follow {
                    explicit: false,
                    can_switch: !parent.limited,
                    direct,
                }
            } else {
                Self::Legacy
            });
        }
        if !enabled {
            return Err("当前对话未启用 Git worktree，请省略 worktree 参数。".into());
        }
        if !supported {
            return Err("只有 access_level 为 workspace_write、sandbox_write 或 full_access 时才可传入 worktree。请省略 worktree 参数。".into());
        }
        if raw == &json!({"action":"follow"}) {
            return Ok(Self::Follow {
                explicit: true,
                can_switch: !parent.limited,
                direct,
            });
        }
        if parent.limited {
            return Err("只读或计划模式不能创建独立工作树。".into());
        }
        match parse_target(raw)? {
            target @ Target::Create { .. } => Ok(Self::Create { target, direct }),
            Target::Enter { .. } => Err("派发时请选择跟随父对话或创建独立工作树。".into()),
        }
    }

    pub(super) fn prepare(
        self,
        parent: &Parent,
        metadata: &Value,
        execution_root: Option<&Path>,
        authorize: Authorize<'_>,
    ) -> Result<Prepared, String> {
        match self {
            Self::Legacy => Ok((None, execution_root.map(Path::to_owned), None)),
            Self::Follow {
                explicit,
                can_switch,
                direct,
            } => {
                let binding = active_parent(&parent.root, metadata)?;
                if let Some(binding) = &binding {
                    authorize(&binding.directory, direct)?;
                }
                let directory = binding
                    .as_ref()
                    .map(|value| value.directory.clone())
                    .or_else(|| explicit.then(|| parent.root.clone()));
                Ok((Some(follow(binding.as_ref(), can_switch)), directory, None))
            }
            Self::Create { target, direct } => {
                let parent_binding = active_parent(&parent.root, metadata)?;
                let source = parent_binding
                    .as_ref()
                    .map_or(parent.root.as_path(), |tree| &tree.directory);
                if source != execution_root.unwrap_or(&parent.root) {
                    return Err(UNAVAILABLE.into());
                }
                let binding = Worktree::new(&parent.root)
                    .and_then(|tree| tree.prepare(target, source, "execute", "approval"))
                    .map_err(|error| error.to_string())?;
                authorize(&binding.directory, direct)
                    .map_err(|error| failed_creation(parent, Some(&binding), error))?;
                Ok((
                    Some(independent(&binding)),
                    Some(binding.directory.clone()),
                    Some(binding),
                ))
            }
        }
    }
}

pub(super) fn failed_creation(parent: &Parent, created: Option<&Binding>, error: String) -> String {
    let Some(binding) = created else {
        return error;
    };
    match Worktree::new(&parent.root).and_then(|tree| tree.discard_unbound_creation(binding)) {
        Ok(()) => error,
        Err(cleanup) => format!(
            "{error}\n新工作树 {}（分支 {}）可能需要处理：{cleanup}",
            binding.directory.display(),
            binding.branch
        ),
    }
}

fn parse_target(raw: &Value) -> Result<Target, String> {
    serde_json::from_value(raw.clone()).map_err(|error| format!("无效工作树目标：{error}"))
}

pub(super) fn revision(metadata: &Value) -> u64 {
    metadata["git_worktree"]["revision"]
        .as_u64()
        .unwrap_or_default()
}

fn active_parent(workspace: &Path, metadata: &Value) -> Result<Option<Binding>, String> {
    if metadata["git_worktree_enabled"] != true || metadata["git_worktree"].is_null() {
        return Ok(None);
    }
    let service = Worktree::new(workspace).map_err(|error| error.to_string())?;
    let directory = service
        .execution_root(metadata)
        .map_err(|error| error.to_string())?;
    if directory == crate::project_git::path_for_git(workspace).as_ref() {
        return Ok(None);
    }
    service
        .inspect(&directory)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn follow(binding: Option<&Binding>, can_switch: bool) -> Value {
    json!({"mode":"follow","can_switch":can_switch,"root":binding,
        "branch":binding.map(|binding| binding.branch.as_str())})
}

fn independent(binding: &Binding) -> Value {
    json!({"mode":"independent","can_switch":true,"root":binding,"branch":binding.branch})
}

pub(super) fn initial_prompt(mut prompt: String, state: Option<&Value>) -> String {
    if let Some(state) = state {
        let mode = if state["mode"] == "independent" {
            "独立工作树"
        } else {
            "跟随父对话"
        };
        let branch = state["branch"].as_str().unwrap_or_default();
        prompt.push_str(&format!("\n\n[Git 工作树]\n绑定：{mode}"));
        if !branch.is_empty() {
            prompt.push_str(&format!("\n当前分支：{branch}"));
        }
        if state["can_switch"] == true {
            prompt.push('\n');
            prompt.push_str(include_str!("../../../prompts/sub_agent/worktree.txt").trim_end());
        }
    }
    prompt
}

pub(super) fn validate_scope(
    workspace: &Path,
    execution: &Path,
    state: &Value,
) -> Result<(), String> {
    match state["mode"].as_str() {
        Some("follow") if state["root"].is_null() && execution.starts_with(workspace) => {
            return Ok(());
        }
        Some("independent" | "follow") if state["root"]["active"] == true => {}
        _ => return Err(UNAVAILABLE.into()),
    }
    let metadata = json!({"git_worktree_enabled":true,"git_worktree":state["root"]});
    let directory = Worktree::new(workspace)
        .and_then(|worktree| worktree.execution_root(&metadata))
        .map_err(|_| UNAVAILABLE.to_owned())?;
    if directory != execution {
        return Err(UNAVAILABLE.into());
    }
    Ok(())
}

fn change_root(
    parent: &Parent,
    record: &mut Value,
    directory: &Path,
    data: &Path,
) -> Result<ChildScope, String> {
    let working = record["working_dir"]
        .as_str()
        .map(Path::new)
        .ok_or(UNAVAILABLE)?;
    let binding = identity(&parent.root, working, directory).map_err(storage)?;
    let saved = &record["rust_scope_identity"];
    if !saved.is_null()
        && (saved["workspace"] != binding["workspace"] || saved["working"] != binding["working"])
    {
        return Err(UNAVAILABLE.into());
    }
    record["execution_root"] = json!(directory);
    record["rust_scope_identity"] = binding;
    ChildScope::bind(object(record)?, &parent.workspace_id, &parent.root, data)
}

impl SubAgents {
    fn parent_worktree(&self, parent: &Parent) -> Result<Value, String> {
        let directory = self
            .registry
            .data_dir()
            .join("conversations")
            .join(&parent.workspace_id);
        if !directory.join(crate::conversation_db::FILENAME).is_file() {
            return Ok(Value::Null);
        }
        Database::open(&directory)?
            .header(&parent.conversation_id)
            .map(|header| header.map_or(Value::Null, |(document, _)| document["metadata"].clone()))
    }

    pub(super) fn apply_parent_worktree(
        &self,
        parent: &Parent,
        record: &mut Value,
        context: &mut Context,
    ) -> Result<Option<ChildScope>, String> {
        if record["asta_owner"]==true || record["rust_worktree"]["mode"] == "independent" {
            return Ok(None);
        }
        let metadata = self.parent_worktree(parent)?;
        if metadata["git_worktree_enabled"] != true {
            return Ok(None);
        }
        let revision = revision(&metadata);
        if revision <= record["worktree_revision"].as_u64().unwrap_or_default() {
            return Ok(None);
        }
        let state = &metadata["git_worktree"];
        let destination = state["directory"]
            .as_str()
            .map(Path::new)
            .ok_or(UNAVAILABLE)?;
        let legacy = record["rust_worktree"].is_null();
        let unavailable_external = legacy && !destination.starts_with(crate::project_git::path_for_git(&parent.root));
        let binding = if unavailable_external {
            None
        } else {
            active_parent(&parent.root, &metadata)?
        };
        let directory = binding
            .as_ref()
            .map_or(parent.root.as_path(), |binding| &binding.directory);
        if !legacy {
            record["rust_worktree"] = follow(
                binding.as_ref(),
                record["rust_worktree"]["can_switch"] == true,
            );
        }
        let scope = change_root(parent, record, directory, self.registry.data_dir())?;
        record["worktree_revision"] = json!(revision);
        context.append_worktree(
            directory,
            state["branch"].as_str().unwrap_or_default(),
            revision,
            !unavailable_external,
        );
        Ok(Some(scope))
    }

    pub(super) fn child_worktree_at_safe_point(
        &self,
        parent: &Parent,
        id: &str,
        context: &mut Context,
    ) -> Result<Option<ChildScope>, String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let live = state.lock()?;
        if live
            .workers
            .get(id)
            .is_none_or(|worker| worker.borrow().cancelled())
        {
            return Ok(None);
        }
        let mut doc = self.registry.task_document(&parent.conversation_id, id).map_err(storage)?;
        let previous_root = context.document["execution_root"].clone();
        let Some(scope) = self.apply_parent_worktree(parent, &mut doc["tasks"][id], context)?
        else {
            return Ok(None);
        };
        let saved = sync_instance(&mut doc, &parent.conversation_id, id).and_then(|()| {
            self.registry
                .store_with_context(&doc, context)
                .map_err(storage)
        });
        if let Err(error) = saved {
            context.document["execution_root"] = previous_root;
            context.document["messages"]
                .as_array_mut()
                .expect("validated context")
                .pop();
            return Err(error);
        }
        Ok(Some(scope))
    }

    pub(super) fn switch_child_worktree(
        &self,
        parent: &Parent,
        id: &str,
        context: &mut Context,
        call_id: &str,
        name: &str,
        args: &Value,
    ) -> Result<(Value, ChildScope), String> {
        let single_call = context.messages().last().is_some_and(|message| {
            message["role"] == "assistant" && message["tool_calls"].as_array().is_some_and(|calls| {
                matches!(calls.as_slice(), [call] if call["id"].as_str() == Some(call_id))
            })
        });
        if !single_call {
            return Err("请在单独的工具批次切换工作树。".into());
        }
        let target = match name {
            tools::ENTER => Some(parse_target(&args["target"])?),
            tools::EXIT => None,
            _ => return Err("未知工作树工具。".into()),
        };
        self.runtime.with_child_worktree_change(parent, |gate| {
            let state = self.parent_state(&parent.conversation_id)?;
            let live = state.lock()?;
            let trees = self.registry.scope_lock(super::parent_locks::Scope::Worktrees).map_err(storage)?;
            let _trees = trees.lock().map_err(storage)?;
            let mut created = None;
            let result = (|| {
                if live.workers.get(id).is_none_or(|worker| worker.borrow().cancelled()) {
                    return Err("子智能体已停止。".into());
                }
                let mut doc = self.registry.task_document(&parent.conversation_id, id).map_err(storage)?;
                let record = &mut doc["tasks"][id];
                let fields = object(record)?;
                let access = Access::parse(&record["access_level"])?;
                let metadata = self.parent_worktree(parent)?;
                if !record_belongs(fields, parent) || !access.supports_worktree()
                    || record["rust_worktree"]["can_switch"] != true || metadata["git_worktree_enabled"] != true
                {
                    return Err("当前子智能体未获准切换工作树。".into());
                }
                let current = record["execution_root"].as_str().or_else(|| record["working_dir"].as_str())
                    .map(PathBuf::from).ok_or(UNAVAILABLE)?;
                let direct = matches!(access, Access::Full);
                let (state, directory) = match target {
                    Some(target) => {
                        let service = Worktree::new(&parent.root).map_err(|error| error.to_string())?;
                        let creating = matches!(target, Target::Create { .. });
                        let source = if creating {
                            gate.require_actor_idle(id, &current)?;
                            ChildScope::bind(fields, &parent.workspace_id, &parent.root, self.registry.data_dir())?;
                            gate.authorize(&parent.root, &current, direct)?;
                            service.checkout_containing(&current).map_err(|error| error.to_string())?
                        } else { parent.root.clone() };
                        let binding = service.prepare(target, &source, "execute", "approval").map_err(|error| error.to_string())?;
                        if creating { created = Some(binding.clone()); }
                        gate.require_unoccupied(&binding.directory, id)?;
                        let owners = self.registry.document().map_err(storage)?;
                        let working = self.execution.actor_gate.working_actors()?;
                        if independent_owner(&owners, &binding.directory, Some(id), |id| working.contains(id))
                            || owners["tasks"].as_object().into_iter().flatten().any(|(actor, record)| {
                                actor != id && working.contains(actor) && record["execution_root"].as_str()
                                    .is_some_and(|directory| super::same_path(Path::new(directory), &binding.directory))
                            })
                        {
                            return Err("目标工作树已被另一子智能体占用。".into());
                        }
                        (independent(&binding), binding.directory)
                    }
                    None => {
                        let binding = active_parent(&parent.root, &metadata)?;
                        let directory = binding.as_ref().map_or_else(|| parent.root.clone(), |binding| binding.directory.clone());
                        (follow(binding.as_ref(), true), directory)
                    }
                };
                gate.authorize(&parent.root, &directory, direct)?;
                if directory != current { gate.require_actor_idle(id, &current)?; }
                let record = &mut doc["tasks"][id];
                record["rust_worktree"] = state;
                record["worktree_revision"] = json!(revision(&metadata));
                let scope = change_root(parent, record, &directory, self.registry.data_dir())?;
                let branch = &record["rust_worktree"]["branch"];
                let mode = &record["rust_worktree"]["mode"];
                let result = json!({"success":true,"state":{"mode":mode,"directory":directory,"branch":branch},
                    "message":"子智能体执行目录已切换。"});
                sync_instance(&mut doc, &parent.conversation_id, id)?;
                let previous = std::mem::replace(&mut context.document["execution_root"], json!(directory));
                context.tool_result(call_id, result.clone());
                if let Err(error) = self.registry.store_with_context(&doc, context) {
                    context.document["execution_root"] = previous;
                    context.document["messages"].as_array_mut().expect("validated context").pop();
                    return Err(storage(error));
                }
                Ok((result, scope))
            })();
            result.map_err(|error| failed_creation(parent, created.as_ref(), error))
        })
    }

    pub(super) fn authorize_child_execution(
        &self,
        parent: &Parent,
        scope: &ChildScope,
    ) -> Result<(), String> {
        if !scope.external_worktree() {
            return Ok(());
        }
        self.runtime.with_child_worktree_change(parent, |gate| {
            gate.authorize(
                &parent.root,
                scope.execution_root(),
                scope.process_mode() == ExecutionMode::Direct,
            )
        })
    }
}

fn independent_owner(
    doc: &Value,
    path: &Path,
    except: Option<&str>,
    still_running: impl Fn(&str) -> bool,
) -> bool {
    doc["tasks"]
        .as_object()
        .into_iter()
        .flatten()
        .any(|(id, record)| {
            except != Some(id)
                && (record["status"] != "terminated" || still_running(id))
                && record["rust_worktree"]["mode"] == "independent"
                && record["rust_worktree"]["root"]["directory"]
                    .as_str()
                    .is_some_and(|directory| super::same_path(Path::new(directory), path))
        })
}

impl SubAgents {
    pub(crate) fn occupies_worktree(&self, path: &Path) -> Result<bool, String> {
        let trees = self.registry.scope_lock(super::parent_locks::Scope::Worktrees).map_err(storage)?;
        let _trees = trees.lock().map_err(storage)?;
        let doc = self.registry.document().map_err(storage)?;
        let working = self.execution.actor_gate.working_actors()?;
        Ok(independent_owner(&doc, path, None, |id| working.contains(id)))
    }

    pub(crate) fn follows_running_worktree(
        &self,
        workspace: &crate::workspace_catalog::RegisteredWorkspace,
        parent: &str,
        path: &Path,
    ) -> std::io::Result<bool> {
        Ok(self
            .live_records(workspace, parent, &workspace.path)?
            .values()
            .any(|record| {
                crate::sub_agents::running(record)
                    && record
                        .get("rust_worktree")
                        .is_none_or(|tree| tree["mode"] != "independent")
                    && record
                        .get("execution_root")
                        .and_then(Value::as_str)
                        .is_none_or(|root| crate::project_git::path_for_git(Path::new(root))
                            .starts_with(crate::project_git::path_for_git(path)))
            }))
    }
}

#[cfg(test)]
#[path = "../../../test/2026-11-30_Rust子智能体工作树/worktrees.rs"]
mod child_worktree_tests;
