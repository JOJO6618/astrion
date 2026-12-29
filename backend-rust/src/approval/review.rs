//! Automatic review of a frozen, server-owned conversation snapshot.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use futures_util::future::BoxFuture;
use ring::digest::SHA256;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::chat::Completion;

use super::{Approval, Decision};

const HISTORY_TOOL: &str = "read_review_history";
const COMMAND_TOOL: &str = "run_command";
const DECISION_TOOL: &str = "approve_decision";
const SYSTEM: &str = include_str!("../../../prompts/auto_approval_agent.txt");

pub(crate) struct ReviewSnapshot {
    prompt: String,
    history: Vec<String>,
    fingerprint: String,
}

impl ReviewSnapshot {
    #[cfg(test)]
    pub(crate) fn capture(item: &Approval, trigger: &str, history: &[Value], batch: &[Value], goal: Option<&str>) -> Self {
        Self::capture_from(item,trigger,"user",history,batch,goal)
    }

    pub(crate) fn capture_from(
        item: &Approval,
        trigger: &str,
        trigger_source: &str,
        history: &[Value],
        batch: &[Value],
        goal: Option<&str>,
    ) -> Self {
        let mut approved_plan = None;
        let mut calls = HashMap::<&str, (&str, &Value)>::new();
        let mut evidence = Vec::new();
        let mut automatic = HashSet::new();
        for row in history.iter().chain(batch) {
            match row["role"].as_str() {
                Some("user") => {
                    let meta = &row["metadata"];
                    let source = crate::message_origin::source(meta);
                    let pending = meta["pending_delivery"] == true;
                    if let Some(text) = user_input(row).filter(|text| !text.trim().is_empty()) {
                        let label = if pending { "真人引导（尚未交主模型）" } else if source == "guidance" { "真人引导" } else { "用户输入" };
                        evidence.push((true, format!("{label}\n{}", indent(text))));
                    } else if (pending || matches!(source, "asta_dispatch" | "goal_review" | "goal_recovery" | "goal_update" | "workflow" | "workflow_notice" | "schedule" | "sub_agent" | "multi_agent_notice" | "background_command" | "git_review" | "chat_handoff" | "workspace_task" | "dream"))
                        && let Some(text) = row["content"].as_str() {
                        automatic.insert(evidence.len());
                        let state = if pending { "（尚未交主模型）" } else { "" };
                        evidence.push((false, format!("自动消息来源 {source}{state}\n{}", indent(text))));
                    }
                }
                Some("assistant") => {
                    calls.clear();
                    if let Some(rows) = row["tool_calls"].as_array() {
                        for call in rows {
                            let function = &call["function"];
                            if let (Some(id), Some(name)) =
                                (call["id"].as_str(), function["name"].as_str())
                            {
                                calls.insert(id, (name, &function["arguments"]));
                            }
                        }
                    }
                }
                Some("tool") => {
                    if let Some((name, arguments)) =
                        row["tool_call_id"].as_str().and_then(|id| calls.remove(id))
                    {
                        let mut text = format!("工具 {name}\n参数\n");
                        render_arguments(&mut text, arguments);
                        let output = row["content"]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| row["content"].to_string());
                        write!(text, "结果\n{}", indent(&output))
                            .expect("String writes are infallible");
                        if name == crate::interactions::SUBMIT_PLAN
                            && let Ok(result)=serde_json::from_str::<Value>(&output)
                            && result["status"]=="approved" && result["success"]==true
                            && result["plan_content"].is_string()
                        {
                            approved_plan=Some(evidence.len());
                        }
                        evidence.push((false, text));
                    }
                }
                _ => {}
            }
        }

        // Recent inputs and paired tool evidence have independent display budgets.
        let mut recent = Vec::new();
        let (mut users, mut tools, mut notices) = (0, 0, 0);
        for (index,(is_user,text)) in evidence.iter().enumerate().rev() {
            if Some(index)==approved_plan {continue;}
            let seen = if automatic.contains(&index) { &mut notices } else if *is_user { &mut users } else { &mut tools };
            if *seen < 5 {
                recent.push(text.as_str());
                *seen += 1;
            }
        }
        recent.reverse();
        let root = item.scope().workspace_root().display();
        let mode = item.scope().execution_mode();
        let request = item.request();
        let source = request.preview.get("remote_source").unwrap_or(&Value::Null);
        let (location, evidence_location) = if source.is_object() {
            (
                format!("远程设备 {}\n远程工作区 {}\n执行目录（相对目标共享根） {}",
                    source["device"].as_str().unwrap_or("未知"), source["workspace"].as_str().unwrap_or("未知"),
                    source["execution_root"].as_str().unwrap_or("目标共享工作区或其当前工作树")),
                "在目标设备的远程工作区当前执行目录中运行，不在控制端运行。",
            )
        } else {
            (format!("本机工作区 {root}"), "在本机工作区的当前执行目录中运行。")
        };
        let mut prompt = format!(
            "【待审操作】\n当前执行环境 {mode:?}\n{location}\n审批类型 {:?}\n需要独立人工裁决 {}\n",
            request.approval_type,
            item.requirements.human_approval_required()
        );
        if request.approval_type == super::ApprovalType::FullAccess {
            prompt.push_str("获批后仅本次命令在沙箱外执行，不改变对话的执行环境。\n");
        }
        if request.tool_name == COMMAND_TOOL {
            prompt.push_str("待审命令的超时以其参数 timeout（秒）为准。\n");
        }
        if let Some(binding) = request.preview.get("remote_binding") {
            writeln!(prompt, "目标环境 {}，目标网络 {}，进程能力 {}，浏览器能力 {}",
                binding["environment"]["execution_mode"].as_str().unwrap_or("未知"),
                binding["environment"]["network_access"].as_str().unwrap_or("未知"),
                binding["process_available"] == true, binding["browser_available"] == true).expect("String writes are infallible");
        }
        if let Some(site) = request.browser_site.as_deref() {
            writeln!(prompt, "当前站点 {site}").expect("String writes are infallible");
        }
        if let Some(url) = request.preview.get("browser_url").and_then(Value::as_str) {
            writeln!(prompt, "当前浏览器 URL {url}").expect("String writes are infallible");
        }
        writeln!(prompt, "【审核取证】\n你的取证工具 run_command {evidence_location}只读沙箱、受限网络和 60 秒超时仅适用于取证命令，不继承待审操作的完全访问权限。\n【任务与证据】")
            .expect("String writes are infallible");
        if let Some(goal)=goal.filter(|s|!s.trim().is_empty()) {
            writeln!(prompt,"当前目标\n{}",indent(goal)).expect("String writes are infallible");
        }
        if let Some(index)=approved_plan {
            writeln!(prompt,"已批准计划\n{}",evidence[index].1).expect("String writes are infallible");
        }
        let trigger = if crate::message_origin::human(trigger_source) {
            format!("用户输入\n{}", indent(trigger))
        } else {
            format!("自动消息来源 {trigger_source}\n{}", indent(trigger))
        };
        writeln!(prompt, "当前任务触发来源 {trigger_source}").expect("String writes are infallible");
        if !recent.contains(&trigger.as_str()) {
            writeln!(prompt, "当前任务触发消息\n{trigger}").expect("String writes are infallible");
        }
        writeln!(
            prompt,
            "近期历史\n{}\n待审工具 {}\n参数",
            recent.join("\n\n"),
            request.tool_name
        )
        .expect("String writes are infallible");
        render_arguments(&mut prompt, &Value::Object(request.arguments.clone()));
        let history: Vec<_> = evidence.into_iter().map(|(_, row)| row).collect();
        let mut digest = ring::digest::Context::new(&SHA256);
        for value in std::iter::once(prompt.as_str()).chain(history.iter().map(String::as_str)).chain(std::iter::once(trigger.as_str())) {
            digest.update(&(value.len() as u64).to_le_bytes());
            digest.update(value.as_bytes());
        }
        let mut fingerprint = String::with_capacity(64);
        for byte in digest.finish().as_ref() {
            write!(fingerprint, "{byte:02x}").expect("String writes are infallible");
        }
        Self {
            prompt,
            history,
            fingerprint,
        }
    }

    pub(crate) fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    fn page(&self, query: HistoryQuery) -> String {
        let keyword = query.query.as_deref().map(str::trim).unwrap_or_default();
        let rows: Vec<_> = self
            .history
            .iter()
            .rev()
            .filter(|row| keyword.is_empty() || row.contains(keyword))
            .skip(query.offset)
            .take(query.count.clamp(1, 20))
            .map(String::as_str)
            .collect();
        if rows.is_empty() {
            "没有匹配的历史记录。".into()
        } else {
            rows.join("\n\n")
        }
    }
}

fn user_input(row: &Value) -> Option<&str> {
    let metadata = &row["metadata"];
    if metadata["hidden"] == true
        || matches!(metadata["visibility"].as_str(), Some("hidden" | "internal"))
    {
        return None;
    }
    match crate::message_origin::source(metadata) {
        "guidance" => metadata["runtime_guidance_original"].as_str(),
        source if crate::message_origin::human(source)
            && metadata["is_auto_generated"] != true && metadata["runtime_injected"] != true =>
        {
            row["content"].as_str()
        }
        _ => None,
    }
}

fn indent(value: &str) -> String {
    value
        .split('\n')
        .map(|line| format!("  {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_arguments(out: &mut String, value: &Value) {
    if let Some(raw) = value.as_str()
        && let Ok(decoded) = serde_json::from_str::<Value>(raw)
        && decoded.is_object()
    {
        render_arguments(out, &decoded);
        return;
    }
    if let Some(fields) = value.as_object() {
        for (key, value) in fields {
            let text = value
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string());
            let field = format!("{key}: {text}");
            writeln!(out, "{}", indent(&field)).expect("String writes are infallible");
        }
    } else {
        writeln!(out, "{}", indent(&value.to_string())).expect("String writes are infallible");
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HistoryQuery {
    #[serde(default)]
    offset: usize,
    #[serde(default = "default_count")]
    count: usize,
    query: Option<String>,
}

fn default_count() -> usize {
    10
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewDecision {
    decision: String,
    reason: String,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ReviewFault {
    pub(crate) code: &'static str,
    pub(crate) reason: &'static str,
}

impl ReviewFault {
    const INVALID: Self = Self {
        code: "review_invalid_decision",
        reason: "审核器返回了无效裁决或不支持的取证请求。",
    };
    const REQUEST: Self = Self {
        code: "review_request_failed",
        reason: "无法完成自动审核模型请求。",
    };
    const LIMIT: Self = Self {
        code: "review_round_limit",
        reason: "审核轮次用尽，未收到有效裁决。",
    };
}

#[cfg(test)]
pub(crate) async fn run(
    snapshot: &ReviewSnapshot,
    max_rounds: usize,
    request: impl for<'a> FnMut(&'a [Value], &'a [Value], usize) -> BoxFuture<'a, Result<Completion, String>> + Send,
) -> Result<(Decision, String), ReviewFault> {
    run_with_evidence(snapshot, max_rounds, None, std::path::Path::new("."), request).await
}

pub(crate) async fn run_with_evidence(
    snapshot: &ReviewSnapshot,
    max_rounds: usize,
    evidence: Option<&dyn crate::workflows::ReviewEvidence>,
    workspace: &std::path::Path,
    mut request: impl for<'a> FnMut(
        &'a [Value],
        &'a [Value],
        usize,
    ) -> BoxFuture<'a, Result<Completion, String>>
    + Send,
) -> Result<(Decision, String), ReviewFault> {
    let mut tools = vec![
        json!({"type":"function", "function":{"name":DECISION_TOOL, "description":"提交最终裁决和简短依据", "parameters":{"type":"object", "properties":{"decision":{"enum":["approved","rejected"],"type":"string"}, "reason":{"type":"string"}}, "required":["decision","reason"],"additionalProperties":false}}}),
        json!({"type":"function", "function":{
            "name":HISTORY_TOOL,
            "description":"只读查询本次冻结的同一对话历史，由近及远分页。query 按区分大小写的连续字面字符串匹配，不支持语义搜索。使用原文短词（如“测试”或“Flutter”），多个关键词分别查询。不确定原文时省略 query，用 offset 和 count 翻页。未命中不代表没有授权。",
            "parameters":{"type":"object", "properties":{"query":{"type":"string"},"offset":{"type":"integer","minimum":0},"count":{"type":"integer","minimum":1,"maximum":20}},"additionalProperties":false}
        }}),
    ];
    if evidence.is_some() {
        tools.push(json!({"type":"function","function":{"name":COMMAND_TOOL,
            "description":"在本次审核绑定的工作区执行只读取证命令；远程操作在目标机执行。固定只读沙箱、受限网络、60秒超时。",
            "parameters":{"type":"object","properties":{"command":{"type":"string"},"intent":{"type":"string"}},"required":["command"],"additionalProperties":false}}}));
    }
    let mut messages = vec![
        json!({"role":"system","content":SYSTEM.trim_end()}),
        crate::message_origin::notice("approval_review", &snapshot.prompt),
    ];
    let mut used_ids = HashSet::new();
    for round in 1..=max_rounds {
        let turn = request(&messages, &tools, round)
            .await
            .map_err(|_| ReviewFault::REQUEST)?;
        let calls = turn.message["tool_calls"]
            .as_array()
            .ok_or(ReviewFault::INVALID)?;
        if calls.is_empty() {
            return Err(ReviewFault::INVALID);
        }
        let mut results = Vec::with_capacity(calls.len());
        for call in calls {
            let id = call["id"]
                .as_str()
                .filter(|id| !id.trim().is_empty())
                .ok_or(ReviewFault::INVALID)?;
            if !used_ids.insert(id.to_owned()) {
                return Err(ReviewFault::INVALID);
            }
            let function = &call["function"];
            let args = function["arguments"].as_str().ok_or(ReviewFault::INVALID)?;
            match function["name"].as_str() {
                Some(DECISION_TOOL) if calls.len() == 1 => {
                    let answer: ReviewDecision =
                        serde_json::from_str(args).map_err(|_| ReviewFault::INVALID)?;
                    let decision =
                        Decision::parse(&answer.decision).map_err(|_| ReviewFault::INVALID)?;
                    let reason = answer.reason.trim();
                    if reason.is_empty() {
                        return Err(ReviewFault::INVALID);
                    }
                    return Ok((decision, reason.chars().take(1024).collect()));
                }
                Some(COMMAND_TOOL) if evidence.is_some() => {
                    #[derive(Deserialize)]
                    #[serde(deny_unknown_fields)]
                    struct Command { command: String, #[serde(default, rename = "intent")] _intent: Option<String> }
                    let command: Command = serde_json::from_str(args).map_err(|_| ReviewFault::INVALID)?;
                    if command.command.trim().is_empty() { return Err(ReviewFault::INVALID); }
                    let value = match tokio::time::timeout(std::time::Duration::from_secs(65),
                        evidence.unwrap().run(workspace, &command.command)).await {
                        Ok(value) => value,
                        Err(_) => json!({"success":false,"error":"审核取证命令超时"}),
                    };
                    results.push(json!({"role":"tool","tool_call_id":id,"content":value.to_string()}));
                }
                Some(HISTORY_TOOL) => {
                    let query: HistoryQuery =
                        serde_json::from_str(args).map_err(|_| ReviewFault::INVALID)?;
                    results.push(json!({"role":"tool", "tool_call_id":id, "content":snapshot.page(query)}));
                }
                _ => return Err(ReviewFault::INVALID),
            }
        }
        messages.push(turn.message);
        messages.extend(results);
    }
    Err(ReviewFault::LIMIT)
}

#[cfg(test)]
#[path = "../../../test/2026-11-24_Rust后端/approval_review_contract.rs"]
mod tests;
