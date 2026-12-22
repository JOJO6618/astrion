use serde_json::{Value, json};

use super::RequestOptions;

const MIN_RESPONSES_OUTPUT_TOKENS: u64 = 16;

/// Tracks the effective input size across the requests of a single task.
#[derive(Default)]
pub(crate) struct RoundBudget {
    last_input: Option<u64>,
    last_estimate: Option<u64>,
}

impl RoundBudget {
    pub(crate) fn new(saved_input: Option<u64>) -> Self {
        Self {
            last_input: saved_input,
            last_estimate: None,
        }
    }

    // Asta compaction sizes history chunks without a provider request.
    pub(crate) fn estimate(messages: &[Value], tools: &[Value]) -> u64 {
        super::tool_results::projected(messages)
            .map(|message| estimate_chars(&message))
            .chain(tools.iter().map(estimate_chars))
            .sum::<u64>().div_ceil(4)
    }

    pub(crate) fn observe_usage(&mut self, usage: Option<&Value>) {
        if let Some(input) = usage.and_then(|usage| {
            ["current_context_tokens", "prompt_tokens", "input_tokens"]
                .iter()
                .find_map(|field| usage[field].as_u64().filter(|tokens| *tokens > 0))
        }) {
            self.last_input = Some(input);
        }
    }

    fn remaining(&mut self, window: u64, estimated: u64) -> u64 {
        // A saved conversation has the last upstream measurement, but no comparable
        // local estimate. Subsequent rounds can account for newly appended tool output.
        let input = match (self.last_input, self.last_estimate) {
            (Some(input), Some(previous)) => {
                input.saturating_add(estimated.saturating_sub(previous))
            }
            (Some(input), None) => input.max(estimated),
            (None, _) => estimated,
        };
        self.last_input = Some(input);
        self.last_estimate = Some(estimated);
        window.saturating_sub(input)
    }

    pub(super) fn apply_chat(
        &mut self,
        options: &mut RequestOptions,
        window: u64,
        messages: &[Value],
        tools: &[Value],
    ) {
        let estimated = messages
            .iter()
            .chain(tools)
            .map(estimate_chars)
            .sum::<u64>()
            .div_ceil(4);
        let available = self.remaining(window, estimated);
        let effective_field = ["max_completion_tokens", "max_tokens"]
            .into_iter()
            .find(|field| options.extra_params.contains_key(*field));
        if let Some(field) = effective_field {
            // An explicit provider override is the effective limit and must fit the same budget.
            let limit = &mut options.extra_params[field];
            if available == 0 {
                *limit = json!(1);
            } else if limit.as_u64().is_some_and(|tokens| tokens > available) {
                *limit = json!(available);
            }
            // Send a single Chat Completions limit when the provider chose the newer field.
            if field == "max_completion_tokens" {
                options.extra_params.shift_remove("max_tokens");
            }
        } else if available == 0 {
            options.max_output_tokens = Some(1);
        } else if let Some(configured) = options.max_output_tokens {
            options.max_output_tokens = Some(configured.min(available));
        }
    }
}

pub(super) fn apply_responses_limits(body: &mut Value, budget: Option<(&mut RoundBudget, u64)>) {
    let available =
        budget.map(|(budget, window)| budget.remaining(window, estimate_responses(body)));
    let configured = body["max_output_tokens"]
        .as_u64()
        .or_else(|| body["max_output_tokens"].as_i64().map(|_| 0));
    let limit = configured
        .map(|limit| limit.min(available.unwrap_or(u64::MAX)))
        .or(available.filter(|limit| *limit < MIN_RESPONSES_OUTPUT_TOKENS));
    if let Some(limit) = limit {
        // The server validates the parameter even when our estimate leaves less room.
        body["max_output_tokens"] = json!(limit.max(MIN_RESPONSES_OUTPUT_TOKENS));
    }
}

fn estimate_responses(body: &Value) -> u64 {
    let input = body["input"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let size = estimate_chars(item);
            if item["type"] == "reasoning" {
                // Replay opaque state intact. Its token cost comes from upstream usage.
                size - item["encrypted_content"]
                    .as_str()
                    .map_or(0, |text| text.len() as u64)
            } else {
                size
            }
        })
        .sum::<u64>();
    let instructions = body["instructions"]
        .as_str()
        .map_or(0, |text| text.len() as u64);
    let tools = body.get("tools").map_or(0, estimate_chars);
    (input + instructions + tools).div_ceil(4)
}

fn estimate_chars(value: &Value) -> u64 {
    match value {
        Value::String(text) => text.len() as u64,
        Value::Array(values) => values.iter().map(estimate_chars).sum(),
        Value::Object(fields) => fields
            .iter()
            .map(|(key, field)| {
                // An inline media URL carries bytes rather than prompt text. Its cost comes from usage.
                let media_url =
                    key == "url" || (key == "image_url" && value["type"] == "input_image")
                    || (key == "audio_url" && value["type"] == "input_audio");
                let inline_media = media_url
                    && field.as_str().is_some_and(|url| {
                        url.starts_with("data:image/") || url.starts_with("data:video/") || url.starts_with("data:audio/")
                    });
                key.len() as u64
                    + if inline_media {
                        0
                    } else {
                        estimate_chars(field)
                    }
            })
            .sum(),
        _ => 4,
    }
}
