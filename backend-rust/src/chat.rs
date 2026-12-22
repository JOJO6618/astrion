pub(crate) mod assistant;
pub(crate) mod sse;

#[cfg(test)]
#[path = "../../test/2026-11-24_Rust后端/chat_stream.rs"]
mod tests;

use std::{sync::Mutex, time::{Duration, Instant}};

use futures_util::StreamExt;
use reqwest::{
    Client, Response,
    header::{self, HeaderMap, HeaderName, HeaderValue},
};
use serde_json::{Map, Value, json};

use assistant::Assistant;
use sse::Decoder;

#[derive(Debug)]
pub struct Completion {
    pub message: Value,
    pub usage: Option<Value>,
    /// Union of raw Responses text/function output intervals. None when no
    /// valid Responses speed sample exists or the protocol is Chat Completions.
    pub responses_duration_ms: Option<u64>,
    /// Chat Completions only, from the first content, reasoning or tool delta.
    pub chat_duration_ms: Option<u64>,
}

pub(crate) enum StreamDelta<'a> {
    /// Provider identity/order for the content delta that follows. Display-only.
    ContentBlock(&'a Value),
    Text(&'a str),
    Thinking(&'a str),
    NativeSummaryThinking(&'a str),
    /// The first nonempty Responses summary fragment, before the full summary is available.
    NativeThinkingStart,
    NativeSummary(&'a str),
    Usage(&'a Value),
    ToolCall(ToolCallDelta<'a>),
    /// Raw Responses arguments for incremental display, never execution.
    ToolCallPreview(ToolCallDelta<'a>),
}

/// Accumulated state of one tool call after the latest stream fragment.
///
/// Both protocols report tool calls the same way once Responses items are
/// translated: a fragment carries an index plus whatever `id`, `name` and
/// `arguments` bytes arrived. The accumulated values let the caller detect a
/// new tool and extract the streamed `intent` without keeping its own buffers.
pub(crate) struct ToolCallDelta<'a> {
    pub index: u64,
    pub id: &'a str,
    pub name: &'a str,
    pub arguments: &'a str,
}

/// Provider-supplied configuration read by the trusted server.
#[derive(Clone, Default)]
pub struct RequestOptions {
    pub headers: Map<String, Value>,
    pub extra_params: Map<String, Value>,
    pub max_output_tokens: Option<u64>,
}

/// Streams one Chat Completions turn and returns the assistant message for the next request.
/// The callback receives text as it arrives, including text from streams that later fail.
/// Completion requires `[DONE]`, or a clean HTTP end after a successful finish reason.
pub async fn complete(
    endpoint: &str,
    api_key: Option<&str>,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    on_text: impl FnMut(&str),
) -> Result<Value, String> {
    complete_with_usage(endpoint, api_key, model, messages, tools, on_text)
        .await
        .map(|completion| completion.message)
}

/// Returns the completed assistant message and any usage reported by the provider.
pub async fn complete_with_usage(
    endpoint: &str,
    api_key: Option<&str>,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    on_text: impl FnMut(&str),
) -> Result<Completion, String> {
    complete_with_options(
        endpoint,
        api_key,
        model,
        messages,
        tools,
        &RequestOptions::default(),
        on_text,
    )
    .await
}

pub(crate) async fn complete_with_options(
    endpoint: &str,
    api_key: Option<&str>,
    model: &str,
    messages: &[Value],
    tools: &[Value],
    options: &RequestOptions,
    mut on_text: impl FnMut(&str),
) -> Result<Completion, String> {
    complete_with_updates(endpoint, api_key, model, messages, tools, options, |delta| {
        if let StreamDelta::Text(text) = delta { on_text(text); }
    }).await
}

pub(crate) async fn complete_with_updates(
    endpoint: &str, api_key: Option<&str>, model: &str, messages: &[Value], tools: &[Value],
    options: &RequestOptions, mut on_delta: impl FnMut(StreamDelta<'_>),
) -> Result<Completion, String> {
    let mut body = json!({"model": model, "messages": messages, "stream": true});
    for message in body["messages"]
        .as_array_mut()
        .expect("messages are an array")
    {
        if let Some(fields) = message.as_object_mut() {
            fields.shift_remove("_frozen_system_prompt");
            fields.shift_remove("display_blocks");
        }
    }
    if !tools.is_empty() {
        body["tools"] = json!(tools);
        body["tool_choice"] = json!("auto");
    }
    if let Some(limit) = options.max_output_tokens.filter(|limit| *limit > 0)
        && !options.extra_params.contains_key("max_completion_tokens")
    {
        body["max_tokens"] = json!(limit);
    }
    apply_extra_params(&mut body, &options.extra_params);
    let headers = request_headers(&options.headers)?;
    let response = post_sse(endpoint, api_key, &body, "Chat Completions", headers).await.map_err(|error| {
        if messages.iter().any(|row|row["role"] == "tool" && row["content"].as_array().is_some_and(|parts|
            parts.iter().any(|p|matches!(p["type"].as_str(),Some("image_url" | "video_url")))))
            && (error.starts_with("Chat Completions HTTP 400") || error.starts_with("Chat Completions HTTP 422"))
        {
            format!("{error}\n本次请求含多模态工具结果，请核对提供商是否支持 tool.content 中的图片或视频。未改用 user 消息。")
        } else { error }
    })?;
    let mut decoder = Decoder::default();
    let mut assistant = Assistant::default();
    let mut first_output = None;
    let mut on_event = |event: &str, data: &str| {
        if event == "error" {
            return Err(format!(
                "Chat Completions stream error: {}",
                error_detail(data)
            ));
        }
        if data.trim() == "[DONE]" {
            return Ok(true);
        }
        let value = serde_json::from_str(data)
            .map_err(|error| format!("invalid Chat Completions SSE chunk: {error}"))?;
        assistant.push_value(value, &mut |delta| {
            if matches!(delta, StreamDelta::Text(_) | StreamDelta::Thinking(_) | StreamDelta::ToolCall(_)) {
                first_output.get_or_insert_with(Instant::now);
            }
            on_delta(delta);
        })?;
        Ok(false)
    };
    let mut stream = response.bytes_stream();
    loop {
        let Some(chunk) = stream.next().await else {
            if decoder.finish(on_event)? || assistant.has_finish_reason() {
                break;
            }
            return Err("Chat Completions stream ended before [DONE] or a successful finish reason".into());
        };
        let chunk = chunk.map_err(|error| {
            format!(
                "Chat Completions stream read failed: {}",
                error.without_url()
            )
        })?;
        if decoder.push(&chunk, &mut on_event)? {
            break;
        }
    }
    let chat_duration_ms = first_output.and_then(|start| u64::try_from(start.elapsed().as_millis()).ok());
    let mut completion = assistant.finish()?;
    completion.chat_duration_ms = chat_duration_ms;
    Ok(completion)
}

pub(crate) async fn post_sse(
    endpoint: &str,
    api_key: Option<&str>,
    body: &Value,
    protocol: &str,
    headers: HeaderMap,
) -> Result<Response, String> {
    let mut request = client()?
        .post(endpoint)
        .headers(headers)
        .header(header::ACCEPT, "text/event-stream")
        .json(body);
    if let Some(key) = api_key.filter(|key| !key.is_empty()) {
        request = request.bearer_auth(key);
    }
    let response = request
        .send()
        .await
        .map_err(|error| format!("{protocol} request failed: {}", crate::net::describe_error(&error)))?;
    let status = response.status();
    if !status.is_success() {
        return Err(http_failure(protocol, response).await);
    }
    if response_is_json(&response) {
        return Err(format!(
            "{protocol} expected an SSE stream (HTTP {status}): {}",
            response_detail(response).await
        ));
    }
    Ok(response)
}

pub(crate) fn request_headers(values: &Map<String, Value>) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    for (name, value) in values {
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| "Invalid configured model header name")?;
        let key = name.as_str();
        if key.starts_with("x-forwarded-")
            || key.starts_with("x-astrion-")
            || matches!(
                key,
                "accept"
                    | "accept-encoding"
                    | "authorization"
                    | "connection"
                    | "content-length"
                    | "content-type"
                    | "cookie"
                    | "expect"
                    | "forwarded"
                    | "host"
                    | "keep-alive"
                    | "proxy-authorization"
                    | "proxy-connection"
                    | "te"
                    | "trailer"
                    | "transfer-encoding"
                    | "upgrade"
            )
        {
            continue;
        }
        let value = value
            .as_str()
            .ok_or("Invalid configured model header value")?;
        let mut value =
            HeaderValue::from_str(value).map_err(|_| "Invalid configured model header value")?;
        value.set_sensitive(true);
        headers.insert(name, value);
    }
    Ok(headers)
}

pub(crate) fn apply_extra_params(body: &mut Value, values: &Map<String, Value>) {
    const PROTECTED: &[&str] = &[
        "api_key",
        "audio",
        "background",
        "base_url",
        "conversation",
        "endpoint",
        "headers",
        "include",
        "input",
        "instructions",
        "messages",
        "modalities",
        "model",
        "n",
        "previous_response_id",
        "store",
        "stream",
        "tool_choice",
        "tools",
        "url",
    ];
    let object = body
        .as_object_mut()
        .expect("model request body is an object");
    for (key, value) in values {
        if !PROTECTED
            .iter()
            .any(|protected| key.eq_ignore_ascii_case(protected))
        {
            object.insert(key.clone(), value.clone());
        }
    }
}

/// 模型请求客户端：代理设置变化（用户开关系统代理）时自动重建。
fn client() -> Result<Client, String> {
    static CACHE: Mutex<Option<(String, Client)>> = Mutex::new(None);
    let proxy = crate::net::resolve(None);
    let key = crate::net::fingerprint(proxy.as_ref());
    let mut cache = CACHE.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((cached, client)) = cache.as_ref()
        && *cached == key
    {
        return Ok(client.clone());
    }
    let client = crate::net::apply(Client::builder(), proxy.as_ref())
        .connect_timeout(Duration::from_secs(300))
        .read_timeout(Duration::from_secs(300))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| format!("model HTTP client initialization failed: {error}"))?;
    *cache = Some((key, client.clone()));
    Ok(client)
}

pub(crate) fn response_is_json(response: &Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|mime| {
            let mime = mime.trim().to_ascii_lowercase();
            mime == "application/json" || mime.ends_with("+json")
        })
}

pub(crate) async fn http_failure(protocol: &str, response: Response) -> String {
    let status = response.status();
    let delay = response.headers().get(header::RETRY_AFTER).and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok().or_else(|| {
            httpdate::parse_http_date(raw).ok().map(|when| {
                let remaining = when.duration_since(std::time::SystemTime::now()).unwrap_or_default();
                remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0)
            })
        }));
    let retry = delay.map(|s| format!(" [Retry-After={s}]")).unwrap_or_default();
    format!("{protocol} HTTP {status}{retry}: {}", response_detail(response).await)
}

pub(crate) async fn response_detail(mut response: Response) -> String {
    const MAX_ERROR_BYTES: usize = 4096;
    let mut body = Vec::new();
    while body.len() < MAX_ERROR_BYTES {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let remaining = MAX_ERROR_BYTES - body.len();
                body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
            }
            Ok(None) => break,
            Err(error) => return format!("could not read error body: {}", error.without_url()),
        }
    }
    error_detail(&String::from_utf8_lossy(&body))
}

pub(crate) fn error_detail(data: &str) -> String {
    match serde_json::from_str::<Value>(data) {
        Ok(value) => provider_error(&value),
        Err(_) if data.trim().is_empty() => "empty error body".into(),
        Err(_) => data.trim().to_owned(),
    }
}

fn provider_error(value: &Value) -> String {
    let error = value
        .get("error")
        .filter(|error| !error.is_null())
        .unwrap_or(value);
    let codes = ["type", "code"].into_iter().filter_map(|key| error[key].as_str())
        .filter(|value| !value.is_empty() && *value != "error").collect::<Vec<_>>();
    let message = error.get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| error.to_string());
    if codes.is_empty() { message } else { format!("{}: {message}", codes.join("/")) }
}
