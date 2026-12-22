use std::{collections::{BTreeMap, HashSet}, path::Path};

use serde_json::{Value, json};
use tokio::{sync::watch, time::Instant};

use crate::{
    conversation_db::Database,
    knowledge::{self, Knowledge, KnowledgeAccess},
    model::{RoundBudget, StreamDelta, retry::{TurnRetries, discard_invalid}},
    runtime::{ModelConfig, todos::operations as todos, tool_call_stream::{ToolCallStream, ToolStreamEvent}},
    tools::{media, read_file, web, write_file::{EDIT_NAME, WRITE_NAME}},
};

use super::{SubAgents, execution::{Parent, Stop, now}, history::{Checkpoint, is_work_id}, protocol::{self, failed}, registry::Registry, scope::ChildScope};

#[derive(Clone)]
pub(super) struct Context {
    pub(super) document: Value,
    pub(super) persisted_messages: usize,
    pub(super) rewrite_history: bool,
    pub(super) threshold: u64,
    pub(super) pending_answer_question: Option<(String, String)>,
}

impl Context {
    pub(super) fn new(record: &Value, prompt: &str) -> Self {
        let prompt = if record["asta_owner"] == true {
            let permission = if record["browser_enabled"] == true { "已授权" } else { "未授权，禁止调用" };
            format!("{prompt}\n\n本子智能体的 browser_use 权限为{permission}。使用前读取 browser-use，遵守所属对话开关和固定执行权限。")
        } else { prompt.to_owned() };
        Self { persisted_messages: 0, rewrite_history:false, threshold:250_000, pending_answer_question: None, document: json!({
            "agent_id":record["agent_id"],"task_id":record["task_id"],"name":record["name"],"working_dir":record["working_dir"],
            "execution_root":record["execution_root"],"asta_owner":record["asta_owner"],"browser_enabled":record["browser_enabled"],"status":"idle","round_id":0,
            "messages":[{"role":"system","content":prompt}],
            "stats":{"runtime_start":now()*1000.0,"api_calls":0,"token_usage":{"prompt":0,"completion":0,"total":0,"cached_input":0}},
        }) }
    }

    pub(super) fn load(registry: &Registry, id: &str) -> Result<Self, String> {
        let document = registry.context(id).map_err(|error| error.to_string())?
            .ok_or("原子智能体上下文不存在。")?;
        if !Self::valid(&document) { return Err("原子智能体上下文无效。".into()); }
        Ok(Self { persisted_messages: document["messages"].as_array().unwrap().len(), rewrite_history:false,
            threshold:250_000, pending_answer_question: None, document })
    }

    pub(super) fn valid(document: &Value) -> bool {
        document["messages"].as_array().is_some_and(|messages| {
            !messages.is_empty() && messages.iter().all(Value::is_object) && messages[0]["role"] == "system"
        })
    }

    pub(super) fn messages(&self) -> &[Value] { self.document["messages"].as_array().expect("validated child context") }

    fn append(&mut self, message: Value) {
        self.document["messages"].as_array_mut().expect("validated child context").push(message);
    }

    pub(super) fn append_worktree(&mut self, directory: &Path, branch: &str, revision: u64, inside: bool) {
        let reason = if inside { String::new() } else { "父对话选择了原工作区外的工作树。子智能体保持原工作区权限。
".to_owned() };
        self.document["execution_root"] = json!(directory);
        self.append(json!({"role":"user","name":format!("worktree_change_{revision}"),
            "content":format!("[工作树环境变更]
{reason}当前执行目录：{}
父对话分支：{branch}", directory.display())}));
    }

    pub(super) fn work_anchor(&self) -> Option<&str> {
        self.document["rust_current_work_id"].as_str().filter(|id| is_work_id(id))
    }

    pub(super) fn append_work(&mut self, work: &Value, execution_root: &str) -> Result<Option<Checkpoint>, String> {
        let message = work["message"].as_str().ok_or("待处理的子智能体消息无效。")?;
        let id = work["rust_work_id"].as_str();
        if id.is_some_and(|id| self.document["rust_applied_work"].as_array()
            .is_some_and(|applied| applied.iter().any(|value| value == id))) {
            return Ok(None);
        }
        let question = &work["rust_answer_question"];
        let checkpoint = id.filter(|id| is_work_id(id) && question.is_null())
            .map(|id| Checkpoint::capture(self, id, message, execution_root));
        let applied = &mut self.document["rust_applied_work"];
        if applied.is_null() { *applied = json!([]); }
        let applied = applied.as_array_mut().ok_or("原子智能体消息游标无效。")?;
        if let Some(id) = id {
            applied.push(json!(id));
            if checkpoint.is_some() {
                self.document["rust_current_work_id"] = json!(id);
            }
        }
        if let (Some(id), Some(generation)) = (question["id"].as_str(), question["generation"].as_str()) {
            self.pending_answer_question = Some((id.into(), generation.into()));
        }
        if work["asta_plan_input"] == true {
            self.append(crate::runtime::asta::time_notice::model_message());
        }
        self.append(json!({"role":"user","content":message}));
        Ok(checkpoint)
    }

    pub(super) fn start(&mut self, round_id: u64) {
        self.document["round_id"] = json!(round_id);
        self.set_status("running", "");
    }

    pub(super) fn set_status(&mut self, status: &str, reason: &str) {
        self.document["status"] = json!(status);
        self.document["end_reason"] = if reason.is_empty() { Value::Null } else { json!(reason) };
        self.document["updated_at"] = json!(now());
    }

    pub(super) fn mark_saved(&mut self) { self.persisted_messages = self.messages().len(); self.rewrite_history=false; }

    fn save(&mut self, registry: &Registry) -> std::io::Result<()> {
        registry.save_context(self)
    }

    pub(super) fn final_output(&self, content: &str) -> (Value, Value) {
        (
            progress(json!({"subtype":"output","content":content,"is_final":true})),
            json!({"status":self.document["status"],"summary":content,
                "success":self.document["end_reason"] == "completed", "stats":self.document["stats"]}),
        )
    }

    fn activity(&self, registry: &Registry, event: Value) -> std::io::Result<()> {
        let id = self.document["task_id"].as_str().ok_or(std::io::ErrorKind::InvalidData)?;
        registry.append_activity(id, &progress(event))
    }

    fn add_stat(&mut self, field: &str) {
        let stats = &mut self.document["stats"];
        stats[field] = json!(stats[field].as_u64().unwrap_or_default().saturating_add(1));
    }

    fn usage(&mut self, usage: Option<&Value>) {
        self.add_stat("api_calls");
        if let Some(usage) = usage.and_then(crate::usage::normalize_usage) {
            let stats = &mut self.document["stats"];
            stats["current_context_tokens"] = json!(usage.current_context_tokens);
            let tokens = &mut stats["token_usage"];
            for (field, amount) in [("prompt", usage.input_tokens), ("completion", usage.output_tokens),
                ("total", usage.total_tokens), ("cached_input", usage.cached_input_tokens)] {
                tokens[field] = json!(tokens[field].as_u64().unwrap_or_default().saturating_add(amount));
            }
        }
    }

    pub(super) fn complete_missing(&mut self, stop: Stop) {
        let messages = self.messages();
        let Some(last_assistant) = messages.iter().rposition(|message| message["role"] == "assistant") else { return; };
        let trailing = &messages[last_assistant + 1..];
        if trailing.iter().any(|message| message["role"] != "tool") { return; }
        let ids = trailing.iter().filter_map(|message| message["tool_call_id"].as_str()).collect::<HashSet<_>>();
        let missing = messages[last_assistant]["tool_calls"].as_array().into_iter().flatten()
            .filter_map(|call| call["id"].as_str()).filter(|id| !ids.contains(id)).map(str::to_owned).collect::<Vec<_>>();
        for id in missing { self.tool_result(&id, json!({"success":false,"error":stop.tool_result()})); }
    }

    pub(super) fn tool_result(&mut self, id: &str, result: Value) {
        let mut message = json!({"role":"tool","tool_call_id":id,"content":result.to_string()});
        media::annotate(&mut message, &result);
        self.append(message);
    }
}

pub(super) enum End {
    Completed(String),
    Timeout,
    Failed(String),
}

pub(super) async fn supervise(app: SubAgents, parent: Parent, id: String, mut stop: watch::Receiver<Stop>,
    scope: ChildScope, mut context: Context, model: ModelConfig, timeout: Option<Instant>) {
    // Waiting instances remain registered, and can be cancelled without ever
    // reaching the model. Their per-round budget starts only after admission.
    let mut permit=None;
    let mut deadline=timeout;
    let mut admission_error=None;
    if context.document["asta_owner"]==true && context.document["asta_plan_child"]!=true {
        match app.assistant_slots(&parent.conversation_id) {
            Ok(slots)=>{
                let acquired=tokio::select!{biased; _=stop.changed()=>None, result=slots.acquire_owned()=>result.ok()};
                if let Some(acquired)=acquired {
                    permit=Some(acquired);
                    match app.assistant_slot_acquired(&parent,&id,&mut context){Ok(value)=>deadline=value,Err(error)=>admission_error=Some(error)}
                } else {admission_error=Some("子智能体已停止。".into());}
            }
            Err(error)=>admission_error=Some(error),
        }
    }
    let worker = Worker { app: &app, parent: &parent, id: &id, scope: &scope, model: &model, timeout:deadline };
    let result = if let Some(error)=admission_error{End::Failed(error)}else{worker.run(&mut context, &mut stop).await.unwrap_or_else(End::Failed)};
    drop(permit);
    if stop.borrow().cancelled() || matches!(result, End::Failed(_) | End::Timeout) {
        if let Some(remote) = scope.remote() { app.runtime.release_remote_child(remote, &id); }
        let runtime = app.runtime.clone();
        let parent = parent.clone();
        let id = id.clone();
        let _ = tokio::task::spawn_blocking(move || runtime.close_child_processes(&parent.workspace_id, &parent.conversation_id, &id)).await;
    }
    if let Err(error) = app.finish(&parent, &id, &mut context, result) {
        eprintln!("Child worker {id}: {error}");
        app.fail_worker(&parent, &id);
    }
}

struct Worker<'a> {
    app: &'a SubAgents,
    parent: &'a Parent,
    id: &'a str,
    scope: &'a ChildScope,
    model: &'a ModelConfig,
    timeout: Option<Instant>,
}

impl Worker<'_> {
    fn write_file(&self, scope: &ChildScope, context: &Context, id: &str, name: &str, args: Value) -> Result<Value, String> {
        self.app.authorize_child_execution(self.parent, scope)?;
        scope.write(&self.app.runtime, self.app.registry.data_dir(), context.work_anchor(), id, name, args, context.messages())
    }

    fn web_enabled(&self, context:&Context) -> Result<bool, String> {
        if context.document["asta_owner"]==true{return Ok(true);}
        let directory = self.app.registry.data_dir().join("conversations").join(&self.parent.workspace_id);
        let database = Database::open(&directory)?;
        if !database.contains(&self.parent.conversation_id)? {
            return Err("无法验证父对话的网络权限。".into());
        }
        Ok(database.field(&self.parent.conversation_id, "metadata", "network_permission")?
            .is_none_or(|value| value != "none"))
    }


    async fn run(&self, context: &mut Context, stop: &mut watch::Receiver<Stop>) -> Result<End, String> {
        let scope = self.scope;
        let remote = scope.remote();
        let remote_execution = if let Some(remote) = remote {
            Some(tokio::select! {
                biased;
                _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                result = self.app.runtime.prepare_remote_child(self.parent, remote, self.id) => result?,
            })
        } else { None };
        let mcp = if remote.is_none() { Some(self.app.mcp_for_child(self.parent, self.id, scope)?) } else { None };
        let mut base_schemas = protocol::child_schemas();
        base_schemas.extend(knowledge::definitions(KnowledgeAccess::ReadOnly));
        base_schemas.extend(web::definitions());
        if scope.can_write(){base_schemas.push(web::save_definition());}
        if !scope.can_write(){base_schemas.retain(|tool|!matches!(tool["function"]["name"].as_str(),Some(WRITE_NAME|EDIT_NAME)));}
        base_schemas.extend(todos::schemas());
        if context.document["asta_owner"] == true {
            base_schemas.extend(self.app.runtime.browser_schemas());
        }
        let mut selected=self.model.clone();
        let mut attempted=HashSet::from([selected.key().to_owned()]);
        let data = self.app.registry.data_dir();
        if let Some(saved) = self.app.registry.stats(self.id).map_err(io_error)?
            && saved["token_usage"]["total"].as_u64().unwrap_or_default() >
                context.document["stats"]["token_usage"]["total"].as_u64().unwrap_or_default()
        {
            context.document["stats"] = saved;
        }
        self.app.runtime.recover_child_billing(
            &self.parent.conversation_id,self.id,&mut context.document["stats"],
        ).await.map_err(io_error)?;
        let child_name = context.document["name"].as_str().filter(|name|!name.trim().is_empty())
            .unwrap_or(self.id).to_owned();
        let mut budget = RoundBudget::new(context.document["stats"]["current_context_tokens"].as_u64());
        let mut rebound_scope = None;
        'round: loop {
            let images=selected.supports_images();
            let videos=selected.supports_videos();
            if remote.is_none() && let Some(updated) = self.app.child_worktree_at_safe_point(self.parent, self.id, context)? {
                rebound_scope = Some(updated);
            }
            let scope = rebound_scope.as_ref().unwrap_or(self.scope);
            scope.check()?;
            self.app.authorize_child_execution(self.parent, scope)?;
            self.app.consume_guidance(self.parent, self.id, context)?;
            if self.timeout.is_some_and(|deadline| Instant::now() >= deadline) { return Ok(End::Timeout); }
            if stop.borrow().cancelled() { return Ok(End::Failed("子智能体已停止。".into())); }
            self.app.consume_guidance(self.parent, self.id, context)?;
            if let Some(remote) = remote { self.app.runtime.check_remote_child(self.parent, remote)?; }
            let mcp_snapshot = if let Some(mcp) = &mcp { Some(tokio::select! {
                biased;
                _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                snapshot = mcp.prepare_tools() => snapshot,
            }) } else { None };
            let mut schemas = base_schemas.clone();
            schemas.push(if selected.local_video() { crate::tools::video::definition(media::READ) } else { media::definition(media::READ) });
            if let Some(snapshot) = &mcp_snapshot { schemas.extend_from_slice(snapshot.schemas()); }
            if let Some(execution) = &remote_execution {
                if execution.process_available { schemas.extend(crate::process_runtime::child_schemas()); }
            } else { schemas.extend(self.app.process_tools(scope)); }
            if remote.is_none() && scope.can_switch_worktree() {
                schemas.extend(crate::worktree::tools::definitions(true));
            }
            let opencode = selected.is_opencode_endpoint();
            if opencode && context.document["external_session_id"].as_str().is_none_or(|id|id.trim().is_empty()) {
                context.document["external_session_id"] = json!(uuid::Uuid::new_v4().simple().to_string());
                // Preserve this actor's provider identity even when the first request fails.
                context.save(&self.app.registry).map_err(io_error)?;
            }
            let external_id = context.document["external_session_id"].as_str().map(str::trim).filter(|id|!id.is_empty());
            let model = external_id.map_or_else(||selected.clone(),|id|selected.clone().with_session(id,false))
                .with_opencode_headers(external_id.filter(|_|opencode),true);
            let mut request = media::project(context.messages(), data, images, videos, selected.local_video()).into_owned();
            for message in &mut request {
                let text = message["content"].as_str().unwrap_or_default();
                if message["metadata"]["compression"].is_object() {
                    *message = crate::message_origin::notice("conversation_summary", text);
                } else if crate::message_origin::is_initial(message) {
                    *message = crate::legacy::dispatch::user_message(message);
                } else if message["role"] == "user" {
                    let source = if message["name"].as_str().is_some_and(|n|n.starts_with("worktree_change_")) {
                        "worktree_change"
                    } else { message["metadata"]["source"].as_str().unwrap_or("delegated_task") };
                    *message = crate::message_origin::notice(source, text);
                }
            }
            let request = crate::mcp::model_messages(&request, images);
            let mut calling = Calling::new(&self.app.registry, self.id);
            let (mut completion, billing) = {
                let mut retries = TurnRetries::default();
                let mut attempt = 0;
                loop {
                    if self.timeout.is_some_and(|deadline| Instant::now() >= deadline) { return Ok(End::Timeout); }
                    if stop.borrow().cancelled() { return Ok(End::Failed("子智能体已停止。".into())); }
                    attempt += 1;
                    let retry = retries.attempt(attempt, true);
                    let mut billing = tokio::select! {
                        biased;
                        _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                        billing = self.app.runtime.begin_child_billing(&self.parent.conversation_id,self.id,
                            &child_name,&context.document["stats"],&model) => billing,
                    };
                    if self.timeout.is_some_and(|deadline| Instant::now() >= deadline) { return Ok(End::Timeout); }
                    let mut stream = ToolCallStream::default();
                    let mut activity_error = None;
                    let mut streamed_usage = None;
                    let mut response = tokio::select! {
                        biased;
                        _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                        response = model.complete_with_updates(&request, &schemas, &mut budget, |delta| {
                            match delta {
                                StreamDelta::Text(text) => billing.observe_text(text),
                                StreamDelta::Usage(value) => streamed_usage = Some(value.clone()),
                                StreamDelta::ToolCall(update) if activity_error.is_none() => {
                                    for event in stream.push(update) {
                                        if let ToolStreamEvent::Preparing {id, name, ..} = event
                                            && let Err(error) = calling.open(&id, &name)
                                        {
                                            activity_error = Some(error);
                                            break;
                                        }
                                    }
                                }
                                _ => (),
                            }
                        }) => response,
                    };
                    if let Some(error) = activity_error { return Err(io_error(error)); }
                    if let Some((usage, duration)) = discard_invalid(&mut response, streamed_usage, |id| {
                        context.messages().iter().filter_map(|m| m["tool_calls"].as_array()).flatten().any(|call| call["id"] == id)
                    }) && let Some(actor) = self.app.runtime.settle_child_billing(&billing, usage.as_ref(), duration).await? {
                        context.usage(usage.as_ref());
                        context.document["stats"]["cost_usd"] = actor["cost_usd"].clone();
                        context.document["stats"]["cost_ledger_requests"] = actor["requests"].clone();
                        context.save(&self.app.registry).map_err(io_error)?;
                    }
                    match response {
                        Ok(completion) => break (completion,billing),
                        Err(error) => {
                            if crate::model::retry::unavailable(&error)
                                && let Some(fallback)=self.app.fallback_model(self.parent,self.id,&attempted)? {
                                attempted.insert(fallback.key().to_owned());
                                selected=fallback.with_session(self.id,false);
                                calling.close();
                                continue 'round;
                            }
                            let Some(retry) = retries.next(&retry, &error) else { return Err(error); };
                            calling.close();
                            let wait = self.timeout.map_or(retry.delay, |deadline| retry.delay.min(deadline.saturating_duration_since(Instant::now())));
                            tokio::select! {
                                biased;
                                _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                                _ = tokio::time::sleep(wait) => (),
                            }
                        }
                    }
                }
            };
            if let Some(actor) = self.app.runtime.settle_child_billing(
                &billing,completion.usage.as_ref(),completion.responses_duration_ms,
            ).await? {
                context.usage(completion.usage.as_ref());
                context.document["stats"]["cost_usd"] = actor["cost_usd"].clone();
                context.document["stats"]["cost_ledger_requests"] = actor["requests"].clone();
            }
            web::annotate(&mut completion.message, context.messages());
            let calls = calls(context.messages(), &completion.message)?;
            let content = completion.message["content"].as_str().unwrap_or_default().to_owned();
            budget.observe_usage(completion.usage.as_ref());
            let compressed = super::compression::compact_with_memory(context, &self.parent.root, data, remote.is_none()).map_err(io_error)?;
            context.append(completion.message);
            context.save(&self.app.registry).map_err(io_error)?;
            if let Some(round) = compressed {
                budget=RoundBudget::new(None);
                context.activity(&self.app.registry,json!({"subtype":"compression","round":round})).map_err(io_error)?;
            }
            if calls.is_empty() { return Ok(End::Completed(content)); }
            if !content.is_empty() {
                context.activity(&self.app.registry, json!({"subtype":"output","content":content,"is_final":false})).map_err(io_error)?;
            }
            let mut switched_scope = None;
            for call in &calls {
                if stop.borrow().cancelled() { return Ok(End::Failed("子智能体已停止。".into())); }
                self.app.authorize_child_execution(self.parent, scope)?;
                let Call { id, name, args } = call;
                let browser = (name == crate::runtime::native_browser::protocol::NAME && context.document["asta_owner"] == true)
                    .then(|| crate::runtime::native_browser::protocol::resolve_declared(&schemas, args));
                let (display_name, display_args) = match &browser {
                    Some(Ok((operation, params))) => (*operation, params),
                    _ => (name.as_str(), args),
                };
                calling.open(id, display_name).map_err(io_error)?;
                context.activity(&self.app.registry, json!({"tool":display_name,"id":id,"args":display_args,"status":"running"})).map_err(io_error)?;
                let mut result_saved = false;
                let result = match name.as_str() {
                    name if remote.is_some() && crate::runtime::remote_child::project_tool(name) => {
                        let child = remote.expect("remote branch");
                        let execution = remote_execution.as_ref().expect("prepared remote execution");
                        tokio::select! {
                            biased;
                            _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                            _ = async {
                                if let Some(deadline) = self.timeout { tokio::time::sleep_until(deadline).await; }
                                else { std::future::pending::<()>().await; }
                            } => return Ok(End::Timeout),
                            result = self.app.runtime.remote_child_tool(self.parent, child, execution,
                                self.id, id, name, args, data, images, videos, selected.local_video()) => result,
                        }
                    }
                    name if crate::worktree::tools::supports(name) => {
                        self.app.switch_child_worktree(self.parent, self.id, context, id, name, args).map(|(result, updated)| {
                            result_saved = true;
                            switched_scope = Some(updated);
                            result
                        })
                    }
                    read_file::NAME if allowed_args(args) => {
                        context.add_stat("files_read");
                        scope.read(&self.app.runtime, args.clone())
                    }
                    WRITE_NAME | EDIT_NAME if allowed_args(args) => {
                        context.add_stat(if name == WRITE_NAME { "write_files" } else { "edit_files" });
                        self.write_file(scope, context, id, name, args.clone())
                    }
                    media::READ => {
                        match scope.file_path(&self.app.runtime, &args["path"]) {
                            Ok(path) if selected.local_video() && crate::tools::video::is_video(&path) => {
                                let root = scope.media_root(&self.app.runtime,&path)?;
                                tokio::select! {
                                    biased;
                                    _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                                    result = crate::tools::video::local(data.to_owned(),root.clone(),root,&Value::Null,&path,args) => Ok(result),
                                }
                            }
                            Ok(path) => {
                                let root = scope.media_root(&self.app.runtime,&path)?;
                                let execution = root.clone();
                                let data = data.to_path_buf();
                                let result = tokio::task::spawn_blocking(move || media::execute(
                                    &data, &root, &execution, &Value::Null, media::READ, &path, images, videos,
                                )).await.map_err(|error| error.to_string())?;
                                Ok(result)
                            }
                            Err(error) => Err(error),
                        }
                    }
                    name if knowledge::is_read_only_tool(name) => {
                        let root = self.parent.root.clone();
                        let data = self.app.registry.data_dir().to_path_buf();
                        let name = name.to_owned();
                        let args = args.clone();
                        tokio::task::spawn_blocking(move || {
                            let knowledge = Knowledge::open(&root, &data).map_err(io_error)?;
                            knowledge.execute_read_only(&name, &args).ok_or("未知知识工具。".into())
                        }).await.map_err(|error| error.to_string())?
                    }
                    web::SAVE => {
                        context.add_stat("web_pages");
                        if !self.web_enabled(context)? {
                            Ok(json!({"success":false,"code":"network_disabled","error":"当前对话已禁止联网。"}))
                        } else {
                            let save = tokio::select! {
                                biased;
                                _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                                result = web::prepare_save(data, args) => result,
                            };
                            match save {
                                Ok(save) => self.write_file(scope, context, id, WRITE_NAME, save.arguments.clone())
                                    .map(|written| {
                                        let warnings = ["versioning_error", "edit_history_error"]
                                            .into_iter().filter_map(|key| written.get(key).cloned().map(|error| (key, error)))
                                            .collect::<Vec<_>>();
                                        let mut result = save.result(written);
                                        for (key, warning) in warnings { result[key] = warning; }
                                        result
                                    }),
                                Err(result) => Ok(result),
                            }
                        }
                    }
                    name if web::supports(name) => {
                        context.add_stat("web_pages");
                        let data = self.app.registry.data_dir();
                        let allowed = match remote_execution.as_ref() {
                            Some(execution) => execution.environment.network_access != "none",
                            None => self.web_enabled(context)?,
                        };
                        if !allowed {
                            Ok(json!({"success":false,"code":"network_disabled","error":"当前对话已禁止联网。"}))
                        } else {
                            tokio::select! {
                                biased;
                                _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                                result = web::execute(data, name, args) => Ok(result),
                            }
                        }
                    }
                    todos::CREATE | todos::UPDATE => {
                        let update = if name == todos::CREATE {
                            todos::create(args, false)
                        } else {
                            todos::update(context.document["todo_list"].clone(), args, false)
                        };
                        update.map(|(list, message)| {
                            let snapshot = todos::snapshot(list.clone());
                            context.document["todo_list"] = list;
                            json!({"success":true,"message":message,"todo_list":snapshot})
                        })
                    }
                    protocol::STATUS => self.app.status(self.parent, args),
                    protocol::ANSWER_OTHER => self.app.answer(self.parent, Some(self.id), args),
                    protocol::ASK_MASTER | protocol::ASK_OTHER => {
                        tokio::select! {
                            biased;
                            _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                            result = self.app.question(self.parent, self.id, name, args) => result,
                        }
                    }
                    crate::runtime::native_browser::protocol::NAME if browser.is_some() => {
                        if context.document["browser_enabled"] != true {
                            Ok(json!({"success":false,"error_code":"browser_disabled","error":"当前子智能体未获浏览器授权。"}))
                        } else if let Some(Err(reason)) = &browser {
                            Err(reason.clone())
                        } else {
                            tokio::select!{biased;_=stop.changed()=>return Ok(End::Failed("子智能体已停止。".into())), result=self.app.browser_tool(self.parent,scope,display_name,display_args)=>result}
                        }
                    }
                    name if super::processes::is_tool(name) => {
                        if name == "run_command" { context.add_stat("commands"); }
                        let cancellation = stop.clone();
                        tokio::select! {
                            biased;
                            _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                            result = self.app.process_tool(scope, self.id, name, args, context.work_anchor(), cancellation) => result,
                        }
                    }
                    name if let (Some(mcp), Some(mcp_snapshot)) = (&mcp, &mcp_snapshot) && mcp_snapshot.allows(name) => {
                        tokio::select! {
                            biased;
                            _ = stop.changed() => return Ok(End::Failed("子智能体已停止。".into())),
                            result = mcp.execute(mcp_snapshot, name, args.clone()) => Ok(result),
                        }
                    }
                    _ => Err("该工具或参数不属于子智能体的固定权限。".into()),
                }.unwrap_or_else(failed);
                if !result_saved {
                    context.tool_result(id, result.clone());
                    context.save(&self.app.registry).map_err(io_error)?;
                }
                context.activity(&self.app.registry, json!({"tool":display_name,"id":id,"args":display_args,"result":result,
                    "status":if result["success"] == false { "error" } else { "done" }})).map_err(io_error)?;
                calling.opened.remove(id);
            }
            if let Some(updated) = switched_scope { rebound_scope = Some(updated); }
        }
    }
}

struct Calling<'a> {
    registry: &'a Registry,
    actor: &'a str,
    opened: BTreeMap<String, String>,
}

impl<'a> Calling<'a> {
    fn new(registry: &'a Registry, actor: &'a str) -> Self {
        Self { registry, actor, opened: BTreeMap::new() }
    }

    fn open(&mut self, id: &str, name: &str) -> std::io::Result<()> {
        if self.opened.contains_key(id) { return Ok(()); }
        self.registry.append_activity(self.actor, &progress(json!({
            "tool":name,"id":id,"status":"calling"
        })))?;
        self.opened.insert(id.into(), name.into());
        Ok(())
    }

    fn close(&mut self) {
        for (id, name) in std::mem::take(&mut self.opened) {
            let _ = self.registry.append_activity(self.actor, &progress(json!({
                "tool":name,"id":id,"status":"cancelled"
            })));
        }
    }
}

impl Drop for Calling<'_> {
    fn drop(&mut self) { self.close(); }
}

fn progress(mut event: Value) -> Value {
    event["type"] = json!("progress");
    event["ts"] = json!((now() * 1000.0) as u64);
    event
}

fn allowed_args(args: &Value) -> bool {
    args.is_object() && ["request_full_access", "full_access_reason", "run_in_background"].iter().all(|key| args.get(key).is_none())
}

struct Call { id: String, name: String, args: Value }

fn calls(previous: &[Value], message: &Value) -> Result<Vec<Call>, String> {
    let mut ids = previous.iter().filter_map(|message| message["tool_calls"].as_array()).flatten()
        .filter_map(|call| call["id"].as_str()).collect::<HashSet<_>>();
    message["tool_calls"].as_array().into_iter().flatten().map(|call| {
        let id = call["id"].as_str().filter(|id| !id.is_empty()).ok_or("模型工具调用缺少 ID。")?;
        if !ids.insert(id) { return Err("模型返回了重复的工具调用 ID。".into()); }
        let name = call["function"]["name"].as_str().ok_or("模型工具调用缺少名称。")?.to_owned();
        let args = serde_json::from_str(call["function"]["arguments"].as_str().unwrap_or_default())
            .map_err(|_| "模型工具调用参数不是完整 JSON。")?;
        Ok(Call { id: id.into(), name, args })
    }).collect()
}

fn io_error(error: std::io::Error) -> String { format!("子智能体上下文写入失败：{error}") }
