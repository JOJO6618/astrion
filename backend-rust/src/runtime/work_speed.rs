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

// A task may contain several reply rounds. Only completed timers are durable.
impl super::store::Task {
    pub(super) fn start_work_round(&mut self, message_id: &str, timestamp: f64) {
        self.work_started_at = timestamp;
        self.work_has_output = false;
        self.work_speed = WorkSpeed::default();
        self.work_speed_message_id = Some(message_id.to_owned());
    }

    pub(super) fn running_timer(&self) -> Value {
        json!({"status":"working", "started_at":super::iso_time(self.work_started_at)})
    }

    pub(super) fn work_summary(&self, end: f64) -> Option<(String, Value)> {
        let id = self.work_speed_message_id.clone()?;
        let start = self.work_started_at;
        let duration = ((end * 1000.0).round() - (start * 1000.0).round()).max(0.0) as u64;
        let mut summary = json!({"work_timer": {
            "status":"completed", "started_at":super::iso_time(start),
            "finished_at":super::iso_time(end.max(start)), "duration_ms":duration
        }});
        if let Some(speed) = self.work_speed.summary(end) {
            summary["token_speed"] = speed;
        }
        Some((id, summary))
    }
}
