use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::timing::OutputTimer;
use super::{
    ToolRequiredMap, has_type, is_truthy, python_json, python_trim, sanitize_tool_arguments,
    string_field, string_or_empty, strip_server_id, value_or, values,
};

/// An error event from the Responses API, or an EOF before completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponsesApiError {
    pub message: String,
    pub code: Option<String>,
}

impl fmt::Display for ResponsesApiError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ResponsesApiError {}

/// Incrementally translate a single Responses SSE stream into Chat-shaped chunks.
#[derive(Debug)]
pub struct ResponsesSseParser {
    required: ToolRequiredMap,
    item_indexes: HashMap<String, usize>,
    output_indexes: HashMap<u64, usize>,
    refusal: String,
    tool_names: Vec<String>,
    tool_ids: Vec<String>,
    arguments: BTreeMap<usize, String>,
    preview_index: Option<usize>,
    summaries: BTreeMap<(String, i64), String>,
    summary_started: bool,
    summary_emitted: bool,
    output_items: BTreeMap<u64, Value>,
    content_indexes: HashMap<String, u64>,
    reasoning: Vec<Value>,
    reasoning_keys: HashSet<String>,
    completed: bool,
    failure: Option<ResponsesApiError>,
    started_at: Instant,
    timer: OutputTimer,
}

impl Default for ResponsesSseParser {
    fn default() -> Self {
        Self::new(ToolRequiredMap::new())
    }
}

impl ResponsesSseParser {
    /// Pass required tool fields from [`super::tool_required_map`].
    pub fn new(required: ToolRequiredMap) -> Self {
        Self {
            required,
            item_indexes: HashMap::new(),
            output_indexes: HashMap::new(),
            refusal: String::new(),
            tool_names: Vec::new(),
            tool_ids: Vec::new(),
            arguments: BTreeMap::new(),
            preview_index: None,
            summaries: BTreeMap::new(),
            summary_started: false,
            summary_emitted: false,
            output_items: BTreeMap::new(),
            content_indexes: HashMap::new(),
            reasoning: Vec::new(),
            reasoning_keys: HashSet::new(),
            completed: false,
            failure: None,
            started_at: Instant::now(),
            timer: OutputTimer::default(),
        }
    }

    /// Convert a decoded SSE line, which may produce zero or more chunks.
    pub fn push_line(&mut self, line: &str) -> Result<Vec<Value>, ResponsesApiError> {
        self.push_line_at(line, self.started_at.elapsed())
    }

    /// Convert a line with an explicit monotonic timestamp measured from the
    /// start of this stream. Use a single clock for all lines in a stream.
    pub fn push_line_at(
        &mut self,
        line: &str,
        at: Duration,
    ) -> Result<Vec<Value>, ResponsesApiError> {
        if let Some(payload) = line.strip_prefix("data:") {
            return self.push_data_at(payload, at);
        }
        self.failure.clone().map_or_else(|| Ok(Vec::new()), Err)
    }

    /// Convert an SSE data payload from an event decoder. Multiple data lines
    /// may be joined with newlines before passing the payload here.
    pub fn push_data(&mut self, payload: &str) -> Result<Vec<Value>, ResponsesApiError> {
        self.push_data_at(payload, self.started_at.elapsed())
    }

    fn push_data_at(
        &mut self,
        payload: &str,
        at: Duration,
    ) -> Result<Vec<Value>, ResponsesApiError> {
        self.preview_index = None;
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        let payload = python_trim(payload);
        if payload.is_empty() || payload == "[DONE]" {
            return Ok(Vec::new());
        }
        let Ok(event) = serde_json::from_str::<Value>(payload) else {
            return Ok(Vec::new());
        };
        let Some(kind) = string_field(&event, "type") else {
            return Ok(Vec::new());
        };
        self.timer.observe(kind, &event, at);
        if let (Some(id), Some(index)) = (event["item"]["id"].as_str().or_else(|| event["item_id"].as_str()), event["output_index"].as_u64()) {
            self.content_indexes.insert(id.to_owned(), index);
        }
        if kind == "response.output_item.done" && let Some(index) = event["output_index"].as_u64() {
            self.output_items.insert(index, strip_server_id(&event["item"]));
        }

        let mut chunks = Vec::new();
        match kind {
            "response.refusal.delta" => self.refusal.push_str(event["delta"].as_str().unwrap_or_default()),
            "response.refusal.done" => {
                if let Some(text) = event["refusal"].as_str() { self.refusal = text.into(); }
            }
            "response.incomplete" => {
                let reason = event["response"]["incomplete_details"]["reason"].as_str().unwrap_or("unspecified");
                let error = ResponsesApiError { code: Some("response_incomplete".into()), message: format!("Responses generation incomplete: {reason}") };
                self.failure = Some(error.clone());
                return Err(error);
            }
            "response.created" => chunks.push(chat_delta(json!({"role": "assistant"}))),
            "response.output_text.delta" => {
                if is_truthy(&event["delta"]) {
                    chunks.push(chat_delta(json!({"content": event["delta"]})));
                }
            }
            "response.reasoning_text.delta" => {
                if is_truthy(&event["delta"]) {
                    chunks.push(chat_delta(json!({"reasoning_content": event["delta"]})));
                }
            }
            "response.reasoning_summary_text.delta" => {
                self.summary_started |= event["delta"].as_str().is_some_and(|delta| !delta.trim().is_empty());
                let delta = string_or_empty(&event["delta"]);
                self.summaries.entry(summary_key(&event)).or_default().push_str(&delta);
            }
            "response.reasoning_summary_text.done" => {
                let buffered = self
                    .summaries
                    .remove(&summary_key(&event))
                    .unwrap_or_default();
                let explicit = string_or_empty(&event["text"]);
                let text = if explicit.is_empty() {
                    buffered
                } else {
                    explicit
                };
                if let Some(chunk) = self.summary_chunk(&text) {
                    chunks.push(chunk);
                }
            }
            "response.output_item.added" => {
                let item = &event["item"];
                if has_type(item, "function_call") {
                    let index = self.tool_names.len();
                    if item["id"].as_str().is_some_and(|id| self.item_indexes.contains_key(id)) {
                        return Err(self.invalid_call("duplicate tool item ID"));
                    }
                    if let Some(output) = event["output_index"].as_u64() && self.output_indexes.insert(output, index).is_some() {
                        return Err(self.invalid_call("duplicate tool output index"));
                    }
                    chunks.push(self.add_call(item));
                }
            }
            "response.function_call_arguments.delta" => {
                let index = self.call_index(&event["item_id"], &event["output_index"])?;
                self.arguments.entry(index).or_default().push_str(&string_or_empty(&event["delta"]));
                self.preview_index = Some(index);
            }
            "response.output_item.done" => {
                let item = &event["item"];
                if has_type(item, "reasoning") {
                    self.collect_reasoning(item);
                } else if has_type(item, "function_call") {
                    let index = self.call_index(&item["id"], &event["output_index"])?;
                    chunks.extend(self.finish_call(index, item));
                }
            }
            "response.completed" => self.complete(&event["response"], &mut chunks),
            "response.failed" | "error" => {
                let error = event_error(kind, &event);
                self.failure = Some(error.clone());
                return Err(error);
            }
            _ => {}
        }
        if matches!(kind, "response.output_text.delta" | "response.reasoning_text.delta" | "response.reasoning_summary_text.done" | "response.output_item.added" | "response.function_call_arguments.delta" | "response.output_item.done") {
            let descriptor = json!({"item_id":event["item_id"].as_str().or_else(|| event["item"]["id"].as_str()),"output_index":event["output_index"].as_u64()
                .or_else(|| event["item_id"].as_str().and_then(|id| self.content_indexes.get(id).copied()))});
            for chunk in &mut chunks { chunk["_content_block"] = descriptor.clone(); }
        }
        Ok(chunks)
    }

    pub(crate) fn summary_started(&self) -> bool { self.summary_started }

    /// Whether a `response.completed` event has been received.
    pub fn is_completed(&self) -> bool {
        self.completed
    }

    /// Check whether EOF followed a successful `response.completed` event.
    pub fn finish(&self) -> Result<(), ResponsesApiError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        if self.completed {
            return Ok(());
        }
        Err(ResponsesApiError {
            message: "Responses 响应流中断（未收到 completed 事件）".into(),
            code: Some("stream_incomplete".into()),
        })
    }

    /// Collected encrypted reasoning items in arrival order, with IDs stripped.
    pub fn reasoning_items(&self) -> &[Value] {
        &self.reasoning
    }

    /// Original completed output order, including assistant message phases.
    pub fn output_items(&self) -> Vec<Value> { self.output_items.values().cloned().collect() }

    fn summary_chunk(&mut self, raw: &str) -> Option<Value> {
        let cleaned = raw.replace("**", "");
        let cleaned = python_trim(&cleaned);
        if cleaned.is_empty() {
            return None;
        }
        let content = if self.summary_emitted {
            format!("\n\n{cleaned}")
        } else {
            cleaned.to_owned()
        };
        self.summary_emitted = true;
        let mut chunk = chat_delta(json!({"reasoning_content": content}));
        chunk["_reasoning_summary"] = json!(cleaned);
        Some(chunk)
    }

    fn add_call(&mut self, item: &Value) -> Value {
        let index = self.tool_names.len();
        let id = string_or_empty(&item["id"]);
        if !id.is_empty() {
            self.item_indexes.insert(id, index);
        }
        let name = value_or(&item["name"], &Value::Null);
        self.tool_names.push(string_or_empty(name));
        self.tool_ids.push(string_or_empty(&item["call_id"]));
        chat_delta(json!({
            "tool_calls": [{
                "index": index,
                "id": item["call_id"],
                "type": "function",
                "function": {"name": value_or(name, &json!("")), "arguments": ""},
            }],
        }))
    }

    pub(crate) fn refusal(&self) -> &str { &self.refusal }

    /// Display-only accumulated arguments. Formal chunks still pass through
    /// sanitization at completion and must not concatenate this preview.
    pub(crate) fn tool_preview(&self) -> Option<crate::chat::ToolCallDelta<'_>> {
        let index = self.preview_index?;
        Some(crate::chat::ToolCallDelta {
            index: index as u64,
            id: self.tool_ids.get(index)?,
            name: self.tool_names.get(index)?,
            arguments: self.arguments.get(&index)?,
        })
    }

    fn invalid_call(&mut self, message: &str) -> ResponsesApiError {
        let error = ResponsesApiError { code: Some("malformed_tool_call".into()), message: message.into() };
        self.failure = Some(error.clone());
        error
    }

    fn call_index(&mut self, item: &Value, output: &Value) -> Result<usize, ResponsesApiError> {
        let by_output = output.as_u64().and_then(|i| self.output_indexes.get(&i)).copied();
        if let Some(id) = item.as_str().filter(|id| !id.is_empty()) {
            if let Some(&index) = self.item_indexes.get(id) && by_output.is_none_or(|other| other == index) {
                return Ok(index);
            }
        } else if let Some(index) = by_output {
            return Ok(index);
        } else if output.is_null() && self.tool_names.len() == 1 {
            return Ok(0);
        }
        Err(self.invalid_call("cannot identify tool call for argument fragment"))
    }

    fn finish_call(&mut self, index: usize, item: &Value) -> Option<Value> {
        let buffered = self.arguments.remove(&index).unwrap_or_default();
        let raw = string_field(item, "arguments")
            .filter(|args| !args.is_empty())
            .map_or(buffered, str::to_owned);
        self.arguments_chunk(index, string_field(item, "name"), raw)
    }

    fn arguments_chunk(&self, index: usize, name: Option<&str>, raw: String) -> Option<Value> {
        let cleaned = sanitize_tool_arguments(name, &Value::String(raw), &self.required);
        (!cleaned.is_empty()).then(|| {
            chat_delta(json!({
                "tool_calls": [{"index": index, "function": {"arguments": cleaned}}],
            }))
        })
    }

    fn collect_reasoning(&mut self, item: &Value) {
        let cleaned = strip_server_id(item);
        let mut sorted = cleaned.clone();
        sorted.sort_all_objects();
        let key: String = python_json(&sorted).chars().take(200).collect();
        if self.reasoning_keys.insert(key) {
            self.reasoning.push(cleaned);
        }
    }

    fn complete(&mut self, response: &Value, chunks: &mut Vec<Value>) {
        self.completed = true;
        if self.refusal.is_empty() {
            for part in values(&response["output"]).iter().flat_map(|item| values(&item["content"])) {
                if has_type(part, "refusal") { self.refusal.push_str(part["refusal"].as_str().unwrap_or_default()); }
            }
        }
        for ((id, _), text) in std::mem::take(&mut self.summaries) {
            if let Some(mut chunk) = self.summary_chunk(&text) {
                chunk["_content_block"] = json!({"item_id":id,"output_index":self.content_indexes.get(&id)});
                chunks.push(chunk);
            }
        }
        if let Some(output) = response["output"].as_array().filter(|items| !items.is_empty()) {
            self.output_items = output.iter().enumerate().map(|(index, item)| (index as u64, strip_server_id(item))).collect();
        }
        for (index, raw) in std::mem::take(&mut self.arguments) {
            if !raw.is_empty() {
                let name = self.tool_names.get(index).map(String::as_str);
                chunks.extend(self.arguments_chunk(index, name, raw));
            }
        }
        for item in values(&response["output"])
            .iter()
            .filter(|item| has_type(item, "reasoning"))
        {
            self.collect_reasoning(item);
        }
        let reason = if self.tool_names.is_empty() {
            "stop"
        } else {
            "tool_calls"
        };
        let mut chunk = json!({"choices": [{"index": 0, "delta": {}, "finish_reason": reason}]});
        if let Some(usage) = map_usage(&response["usage"]) {
            chunk["usage"] = usage;
        }
        chunk["_response_output_timing"] = self.timer.summary();
        chunks.push(chunk);
    }
}

fn chat_delta(delta: Value) -> Value {
    json!({"choices": [{"index": 0, "delta": delta}]})
}

fn summary_key(event: &Value) -> (String, i64) {
    let index = match &event["summary_index"] {
        Value::Number(number) => number
            .as_i64()
            .unwrap_or_else(|| number.as_f64().unwrap_or_default() as i64),
        Value::String(text) => python_trim(text).parse().unwrap_or_default(),
        Value::Bool(value) => i64::from(*value),
        _ => 0,
    };
    (string_or_empty(&event["item_id"]), index)
}

fn map_usage(usage: &Value) -> Option<Value> {
    let reasoning = &usage["output_tokens_details"]["reasoning_tokens"];
    if ["input_tokens", "output_tokens", "total_tokens"]
        .into_iter()
        .all(|field| usage[field].as_u64().is_none())
        && reasoning.as_u64().is_none()
    {
        return None;
    }
    let zero = json!(0);
    let prompt = value_or(&usage["input_tokens"], &zero);
    let completion = value_or(&usage["output_tokens"], &zero);
    let total = if is_truthy(&usage["total_tokens"]) {
        usage["total_tokens"].clone()
    } else {
        token_total(prompt, completion)
    };
    let mut mapped =
        json!({"prompt_tokens": prompt, "completion_tokens": completion, "total_tokens": total});
    let cached = &usage["input_tokens_details"]["cached_tokens"];
    if !cached.is_null() {
        mapped["prompt_tokens_details"] = json!({"cached_tokens": cached});
    }
    if !reasoning.is_null() {
        mapped["completion_tokens_details"] = json!({"reasoning_tokens": reasoning});
    }
    Some(mapped)
}

fn token_total(prompt: &Value, completion: &Value) -> Value {
    if let (Some(left), Some(right)) = (prompt.as_u64(), completion.as_u64())
        && let Some(total) = left.checked_add(right)
    {
        return total.into();
    }
    if let (Some(left), Some(right)) = (prompt.as_i64(), completion.as_i64())
        && let Some(total) = left.checked_add(right)
    {
        return total.into();
    }
    if let (Some(left), Some(right)) = (prompt.as_str(), completion.as_str()) {
        return json!(format!("{left}{right}"));
    }
    let number = |value: &Value| match value {
        Value::Bool(value) => f64::from(*value),
        other => other.as_f64().unwrap_or_default(),
    };
    json!(number(prompt) + number(completion))
}

fn event_error(kind: &str, event: &Value) -> ResponsesApiError {
    let (error, message, default) = if kind == "response.failed" {
        let error = &event["response"]["error"];
        (error, &error["message"], "Responses 响应失败")
    } else {
        (
            event,
            value_or(&event["message"], &event["error"]),
            "Responses 流式错误",
        )
    };
    let message = string_or_empty(message);
    ResponsesApiError {
        message: if message.is_empty() {
            default.into()
        } else {
            message
        },
        code: string_field(error, "code").map(str::to_owned),
    }
}
