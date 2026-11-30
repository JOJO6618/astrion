use serde_json::{Value, json};

use crate::{
    chat::Completion,
    usage::{SpeedSample, normalize_usage},
};

#[derive(Default)]
pub(crate) struct WorkSpeed {
    output_tokens: u64,
    duration_ms: u64,
    requests: u64,
}

impl WorkSpeed {
    pub(crate) fn record(&mut self, sample: SpeedSample) {
        if let (Some(tokens), Some(duration)) = (sample.output_tokens, sample.duration_ms)
            && tokens > 0
            && duration > 0
        {
            self.output_tokens = self.output_tokens.saturating_add(tokens);
            self.duration_ms = self.duration_ms.saturating_add(duration);
            self.requests += 1;
        }
    }

    pub(crate) fn summary(&self, timestamp: f64) -> Option<Value> {
        (self.requests > 0).then(|| {
            let avg_tps = self.output_tokens as f64 / (self.duration_ms as f64 / 1000.0);
            json!({
                "avg_tps": (avg_tps * 10.0).round_ties_even() / 10.0,
                "output_tokens": self.output_tokens,
                "duration_ms": self.duration_ms,
                "requests": self.requests,
                "updated_at": super::iso_time(timestamp),
            })
        })
    }
}

pub(crate) fn sample(completion: &Completion) -> SpeedSample {
    let usage = completion.usage.as_ref();
    let output = usage
        .and_then(normalize_usage)
        .map_or(0, |tokens| tokens.output_tokens);
    if let Some(duration_ms) = completion.chat_duration_ms {
        return SpeedSample {
            output_tokens: Some(output),
            duration_ms: Some(duration_ms),
        };
    }
    super::billing::responses_speed(usage, output, completion.responses_duration_ms)
}

pub(super) fn event(message_id: &str, mut summary: Value) -> Value {
    summary["message_id"] = json!(message_id);
    json!({"token_speed": summary})
}
