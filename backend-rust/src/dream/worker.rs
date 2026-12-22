use std::{path::{Path, PathBuf}, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::{catalog::CatalogSource, model::retry::Attempt, process_runtime::{ExecutionMode, Invocation, Network, Owner, ProcessResources, SandboxAccess, Scope}, runtime::{ModelConfig, Runtime}};
use super::state;

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    session: String,
    messages: Vec<Value>,
    attempts: u16,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    context_tokens: u64,
    #[serde(default)]
    compactions: u64,
    #[serde(default)]
    retry_day: String,
    #[serde(default)]
    empty_turns: u16,
    #[serde(default)]
    compact_attempts: u16,
}

pub(crate) fn select_model(source: &CatalogSource, configured: &str, default_level: &str) -> Result<ModelConfig, String> {
    let catalog = source.load();
    let preferences: Value = std::fs::read(source.host_data_dir().join("personalization.json"))
        .ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    let preferred = preferences[format!("sub_agent_model_{default_level}")].as_str().unwrap_or_default();
    let low = preferences["sub_agent_model_low"].as_str().unwrap_or_default();
    let selected = if configured.is_empty() { preferred } else { configured };
    let candidates = [selected, low, catalog.default_key().unwrap_or_default()];
    let mut error = "No available model configured".to_owned();
    for key in candidates.into_iter().filter(|key| !key.is_empty()) {
        match catalog.select(Some(key), true).and_then(ModelConfig::from_catalog) {
            Ok(model) => return Ok(model),
            Err(reason) => error = reason,
        }
    }
    Err(error)
}

pub(super) struct Worker<'a> {
    pub runtime: &'a Runtime,
    pub catalog: &'a CatalogSource,
    pub root: &'a Path,
    pub session: &'a str,
    pub id: &'a str,
    pub model: ModelConfig,
    pub cancel: &'a CancellationToken,
}

impl Worker<'_> {
    pub async fn run(&self, system: &str, task: &str) -> Result<String, String> {
        let path = self.root.join(format!("{}.context.json", self.id));
        let mut checkpoint = if path.is_file() { state::read::<Checkpoint>(&path)? } else {
            Checkpoint { session: self.session.into(), messages: vec![
                json!({"role":"system","content":format!("{system}\n{}",crate::message_origin::RULES)}), crate::message_origin::notice("dream",task)], attempts: 0, content: None,
                context_tokens: 0, compactions: 0, retry_day: String::new(), empty_turns: 0, compact_attempts: 0 }
        };
        let day = jiff::Zoned::now().date().to_string();
        if checkpoint.retry_day != day {
            checkpoint.attempts = 0;
            checkpoint.empty_turns = 0;
            checkpoint.compact_attempts = 0;
            checkpoint.retry_day = day;
        }
        if checkpoint.session != self.session { return Err("Dream worker session changed".into()); }
        if let Some(content) = &checkpoint.content { return Ok(content.clone()); }
        // A crash can leave tool calls without results. These tools are read-only,
        // so complete only the missing calls and persist the paired batch.
        if let Some(index) = checkpoint.messages.iter().rposition(|m| m["role"] == "assistant") {
            let pending = crate::legacy::interrupted_chat_tool_results(&checkpoint.messages[index], &checkpoint.messages[index + 1..]);
            checkpoint.messages.extend(pending);
        }
        state::save(&path, &checkpoint)?;
        let model = self.model.clone().with_session(self.session, false);
        let tools = definitions();
        let mut processes = ProcessResources::default();
        processes.configure_isolated(self.catalog.deploy_config_dir(), self.catalog.host_data_dir()).map_err(|e| e.to_string())?;
        let mut models=vec![model];
        let catalog=self.catalog.load();
        let preferences:Value=std::fs::read(self.catalog.host_data_dir().join("personalization.json")).ok()
            .and_then(|bytes|serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        for key in [preferences["sub_agent_model_low"].as_str().unwrap_or_default(),catalog.default_key().unwrap_or_default()] {
            if !key.is_empty() && !models.iter().any(|model|model.key()==key)
                && let Ok(model)=catalog.select(Some(key),true).and_then(ModelConfig::from_catalog) {
                models.push(model.with_session(self.session,false));
            }
        }
        let mut result=Err("No Dream model is available".to_owned());
        for model in models {
            result=self.run_turns(&model,&tools,&path,&mut checkpoint,&mut processes).await;
            let unavailable=result.as_ref().err().is_some_and(|error|crate::model::retry::unavailable(error));
            if !unavailable || self.cancel.is_cancelled() { break; }
            checkpoint.attempts=0;
            state::save(&path,&checkpoint)?;
        }
        processes.shutdown();
        result
    }

    async fn run_turns(&self, model: &ModelConfig, tools: &[Value], path: &Path,
        checkpoint: &mut Checkpoint, processes: &mut ProcessResources) -> Result<String, String> {
        loop {
            if self.cancel.is_cancelled() { return Err("Dream paused".into()); }
            if checkpoint.context_tokens >= model.context_limit() * 3 / 4 {
                self.compact(model, path, checkpoint).await?;
            }
            if checkpoint.attempts >= 10 { return Err("Dream model request exhausted its retries".into()); }
            if checkpoint.empty_turns >= 10 { return Err("Dream worker did not submit a report or use a tool".into()); }
            checkpoint.attempts += 1;
            state::save(path, checkpoint)?;
            let mut billing = self.runtime.begin_child_billing("asta_dream", self.session, self.id, &Value::Null, model).await;
            let request = model.complete(&checkpoint.messages, tools, |text| billing.observe_text(text));
            let completion = tokio::select! {
                _ = self.cancel.cancelled() => return Err("Dream paused".into()),
                result = request => result,
            };
            let completion = match completion {
                Ok(completion) => completion,
                Err(error) => {
                    let retry = Attempt::new(checkpoint.attempts, true);
                    if !retry.retry_summary(&error) { return Err(error); }
                    tokio::select! { _ = self.cancel.cancelled() => return Err("Dream paused".into()), _ = retry.wait_after(&error) => () }
                    continue;
                }
            };
            self.runtime.settle_child_billing(&billing, completion.usage.as_ref(), completion.responses_duration_ms).await?;
            checkpoint.attempts = 0;
            checkpoint.context_tokens = completion.usage.as_ref().and_then(crate::usage::normalize_usage)
                .map_or(checkpoint.context_tokens, |usage| usage.current_context_tokens);
            let calls = completion.message["tool_calls"].as_array().cloned().unwrap_or_default();
            checkpoint.messages.push(completion.message);
            state::save(path, checkpoint)?;
            if calls.is_empty() {
                checkpoint.empty_turns += 1;
                checkpoint.messages.push(crate::message_origin::notice("dream", "请继续阅读本批资料，完成后用 finish_task 的 content 提交报告。"));
                state::save(path, checkpoint)?;
                continue;
            }
            let mut useful = false;
            let mut content = None;
            for call in calls {
                let function = &call["function"];
                let arguments: Value = function["arguments"].as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| function["arguments"].clone());
                let result = match function["name"].as_str() {
                    Some("finish_task") => match arguments["content"].as_str().filter(|s| !s.trim().is_empty()) {
                        Some(text) => { content = Some(text.to_owned()); json!({"success":true}) },
                        None => json!({"success":false,"error":"content is required"}),
                    },
                    Some("run_command") => self.command(processes, &arguments).await,
                    _ => json!({"success":false,"error":"Unknown Dream tool"}),
                };
                useful |= result["success"] == true;
                checkpoint.messages.push(json!({"role":"tool","tool_call_id":call["id"],"content":result.to_string()}));
                // The report and the successful finish receipt commit together.
                // Recovery never needs a second paid generation after submission.
                checkpoint.content = content.clone();
                state::save(path, checkpoint)?;
            }
            if let Some(content) = content { return Ok(content); }
            checkpoint.empty_turns = if useful { 0 } else { checkpoint.empty_turns + 1 };
            state::save(path,checkpoint)?;
        }
    }

    async fn compact(&self, model: &ModelConfig, path: &Path, checkpoint: &mut Checkpoint) -> Result<(), String> {
        let mut messages = checkpoint.messages.clone();
        messages.push(crate::message_origin::notice("summary_request", "整理这次 Dream 工作者的接续记录。保留已读文件及精确行号/字符偏移、所有已发现事实及出处、当前未读范围、待核实疑点和报告草稿。只输出接续记录，继续由同一逻辑工作者读完原始材料。"));
        let completion = loop {
            if checkpoint.compact_attempts >= 10 { return Err("Dream continuation exhausted its retries".into()); }
            checkpoint.compact_attempts += 1;
            state::save(path, checkpoint)?;
            let request = self.runtime.auxiliary_completion(model, "asta_dream", self.session, self.id, &messages, &[]);
            let result = tokio::select! { _ = self.cancel.cancelled() => return Err("Dream paused".into()), result = request => result };
            match result {
                Ok(completion) if completion.message["content"].as_str().is_some_and(|s| !s.trim().is_empty()) => break completion,
                result => {
                    let error = result.err().unwrap_or_else(|| crate::model::retry::EMPTY_REPLY.into());
                    let retry = Attempt::new(checkpoint.compact_attempts, true);
                    if !retry.retry_summary(&error) { return Err(error); }
                    tokio::select! { _ = self.cancel.cancelled() => return Err("Dream paused".into()), _ = retry.wait_after(&error) => () }
                }
            }
        };
        state::save(&self.root.join(format!("{}-context-{}.json", self.id, checkpoint.compactions + 1)), checkpoint)?;
        checkpoint.messages = vec![checkpoint.messages[0].clone(), checkpoint.messages[1].clone(),
            crate::message_origin::notice("conversation_summary", completion.message["content"].as_str().unwrap_or_default()),
            crate::message_origin::notice("dream", "按记录继续读取未读范围，最后用 finish_task 提交。")];
        checkpoint.context_tokens = 0;
        checkpoint.compactions += 1;
        checkpoint.compact_attempts = 0;
        state::save(path, checkpoint)
    }

    async fn command(&self, processes: &mut ProcessResources, args: &Value) -> Value {
        let result = async {
            let command = args["command"].as_str().filter(|s| !s.trim().is_empty()).ok_or("command is required")?;
            let timeout = args["timeout"].as_f64().unwrap_or(30.0);
            if !timeout.is_finite() || !(0.0..=120.0).contains(&timeout) || timeout == 0.0 { return Err("Invalid command timeout".into()); }
            let root: PathBuf = self.root.canonicalize().map_err(|e| e.to_string())?;
            let scope = Scope {
                owner: Owner { user: "host".into(), workspace_id: "dream".into(), workspace: root.clone(),
                    conversation: self.session.into(), actor: Some(self.id.into()) },
                execution_root: root, access: SandboxAccess { write: false, network: Network::None },
                mode: ExecutionMode::Sandbox, approval_required: false,
            };
            let operation = processes.start_child(scope, Invocation::Command { command: command.into(),
                timeout: Duration::from_secs_f64(timeout), background: false, full_access: false, modified_files: vec![] }, None, None, None)
                .map_err(|e| e.to_string())?;
            let (result, _) = operation.finish_with_interrupt(self.cancel).await;
            Ok::<Value, String>(result)
        }.await;
        result.unwrap_or_else(|error| json!({"success":false,"error":error}))
    }
}

fn definitions() -> Vec<Value> {
    vec![
        json!({"type":"function","function":{"name":"run_command","description":"Read and search the fixed Dream batch files using a read-only, network-disabled sandbox command.",
            "parameters":{"type":"object","properties":{"command":{"type":"string"},"timeout":{"type":"number","exclusiveMinimum":0,"maximum":120},"intent":{"type":"string"}},"required":["command"],"additionalProperties":false}}}),
        json!({"type":"function","function":{"name":"finish_task","description":"Submit the complete report. The host saves the Markdown and releases this worker.",
            "parameters":{"type":"object","properties":{"content":{"type":"string","minLength":1}},"required":["content"],"additionalProperties":false}}}),
    ]
}
