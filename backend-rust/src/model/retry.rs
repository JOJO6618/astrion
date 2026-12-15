//! Retries one model request before its output enters conversation history.
use std::time::Duration;
use serde_json::{Value, json};
use crate::goals::GoalFailure;

const MAX_ATTEMPTS: u16 = 10;
const RETRY_DELAY: Duration = Duration::from_secs(10);
pub(crate) const EMPTY_REPLY: &str = "Model returned no final text, tool call, or refusal";
pub(crate) const MALFORMED_CALL: &str = "Malformed model tool call: ";

/// Configuration, authorization and exhausted-account errors warrant another
/// configured model; temporary transport/rate-limit errors keep normal retries.
pub(crate) fn unavailable(error: &str) -> bool {
    let error = error.to_lowercase();
    ["http 401", "http 403", "http 404", "model_not_found", "invalid_api_key",
        "insufficient_quota", "account_deactivated"].iter().any(|marker| error.contains(marker))
}

fn empty_output(error: &str) -> bool {
    matches!(error, EMPTY_REPLY | "Chat Completions ended with no assistant output or finish reason")
}

pub(crate) fn invalid_output(error: &str) -> bool {
    empty_output(error) || error.starts_with(MALFORMED_CALL)
}

pub(crate) struct Attempt {
    number: u16,
    limit: u16,
    pub(crate) delay: Duration,
}

impl Attempt {
    pub(crate) fn new(number: u16, enabled: bool) -> Self {
        Self { number, limit: if enabled { MAX_ATTEMPTS } else { 1 }, delay: RETRY_DELAY }
    }

    pub(crate) fn should_retry(&self, error: &str) -> bool {
        self.number < self.limit && GoalFailure::from_message(error).reason() == "retryable"
    }

    pub(crate) fn delay_for(error: &str) -> Duration {
        GoalFailure::provider_delay(error).unwrap_or(RETRY_DELAY)
    }

    fn retry_delay(&self, error: &str) -> Duration {
        // Only reqwest's pre-send connect classification is eligible. Never replay
        // a possibly sent POST early, even if its error text mentions a connection.
        if error.starts_with("request_error: connect:") && GoalFailure::provider_delay(error).is_none() {
            return match self.number {
                1 => Duration::from_millis(500),
                2 => Duration::from_secs(1),
                3 => Duration::from_secs(2),
                4 => Duration::from_secs(4),
                5 => Duration::from_secs(8),
                _ => RETRY_DELAY,
            };
        }
        Self::delay_for(error)
    }

    fn delay_seconds(&self) -> Value {
        if self.delay.subsec_nanos() == 0 { json!(self.delay.as_secs()) }
        else { json!(self.delay.as_secs_f64()) }
    }

    pub(crate) fn start_event(&self) -> Value {
        json!({"attempt":self.number,"max_attempts":self.limit})
    }

    pub(crate) fn error_event(&self, error: &str) -> Value {
        json!({"message":error,"retry":true,"fatal":false,"retry_in":self.delay_seconds(),
            "attempt":self.number,"max_attempts":self.limit})
    }

    pub(crate) fn reset_event(&self) -> Value {
        json!({"reason":"discarded_attempt","attempt":self.number + 1,
            "max_attempts":self.limit,"retry_in":self.delay_seconds()})
    }

    pub(crate) async fn wait(&self) { tokio::time::sleep(self.delay).await; }

    pub(crate) async fn wait_after(&self, error: &str) {
        tokio::time::sleep(self.retry_delay(error)).await;
    }

    pub(crate) fn retry_summary(&self, error: &str) -> bool {
        (self.number < self.limit && empty_output(error)) || self.should_retry(error)
    }
}

/// The decoder already checked IDs within this batch. A rejected attempt must
/// never reserve an ID in the caller's set of committed calls.
pub(crate) fn check_reply(message: &Value, used: impl Fn(&str) -> bool) -> Result<(), String> {
    if let Some(calls) = message["tool_calls"].as_array().filter(|calls| !calls.is_empty()) {
        for call in calls {
            if let Some(id) = call["id"].as_str().filter(|id| used(id)) {
                return Err(format!("{MALFORMED_CALL}duplicate tool call ID: {id}"));
            }
        }
    } else if message["content"].as_str().unwrap_or_default().trim().is_empty() {
        return Err(EMPTY_REPLY.into());
    }
    Ok(())
}

/// Keep reported usage when the decoder rejects the finished tool batch.
/// Valid completions and transport failures follow the caller's regular path.
pub(crate) fn discard_invalid(
    result: &mut Result<crate::chat::Completion, String>,
    streamed_usage: Option<Value>,
    used: impl Fn(&str) -> bool,
) -> Option<(Option<Value>, Option<u64>)> {
    match result {
        Ok(reply) => {
            let reason = check_reply(&reply.message, used).err()?;
            let usage = reply.usage.take().or(streamed_usage);
            let duration = reply.responses_duration_ms;
            *result = Err(reason);
            Some((usage, duration))
        }
        Err(reason) if invalid_output(reason) => Some((streamed_usage, None)),
        Err(_) => None,
    }
}

#[derive(Default)]
pub(crate) struct TurnRetries {
    malformed: u16,
    empty: u16,
    transport: u16,
    next_limit: Option<u16>,
}

impl TurnRetries {
    pub(crate) fn attempt(&self, number: u16, enabled: bool) -> Attempt {
        let mut attempt = Attempt::new(number, enabled);
        if enabled && let Some(limit) = self.next_limit { attempt.limit = limit; }
        attempt
    }

    pub(crate) fn next(&mut self, attempt: &Attempt, error: &str) -> Option<Attempt> {
        if attempt.limit == 1 { return None; }
        let (count, retries, delay) = if error.starts_with(MALFORMED_CALL) {
            (&mut self.malformed, 2, Duration::ZERO)
        } else if empty_output(error) {
            (&mut self.empty, 1, Duration::ZERO)
        } else if GoalFailure::from_message(error).reason() == "retryable" {
            (&mut self.transport, MAX_ATTEMPTS - 1, attempt.retry_delay(error))
        } else { return None; };
        if *count >= retries { return None; }
        let limit = attempt.number + retries - *count;
        *count += 1;
        self.next_limit = Some(limit);
        Some(Attempt { number: attempt.number, limit, delay })
    }
}

#[cfg(test)]
#[path = "../../../test/2026-11-27_Rust模型断流重试/retry_contract.rs"]
mod tests;
