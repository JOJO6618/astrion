use jiff::{Timestamp, tz::TimeZone};
use serde_json::{Value, json};

pub(crate) const LAST_FINISHED_AT: &str = "last_main_task_finished_at";
const NOTICE_SOURCE: &str = "conversation_idle_notice";
const IDLE_SECONDS: f64 = 60.0 * 60.0;

pub(crate) fn record_finish(metadata: &mut Value, finished_at: f64) {
    metadata[LAST_FINISHED_AT] = json!(finished_at);
}

pub(crate) fn notice(metadata: &Value, sent_at: f64) -> Option<Value> {
    let finished_at = metadata[LAST_FINISHED_AT].as_f64()?;
    if sent_at - finished_at < IDLE_SECONDS || !sent_at.is_finite() {
        return None;
    }
    let zone = TimeZone::system();
    let finished = Timestamp::from_second(finished_at.floor() as i64)
        .ok()?
        .to_zoned(zone.clone());
    let sent = Timestamp::from_second(sent_at.floor() as i64)
        .ok()?
        .to_zoned(zone);
    let format = "%Y-%m-%d %H:%M:%S (UTC%:z)";
    let content = format!(
        "上次对话结束时间为 {}\n用户现发送消息的时间为 {}",
        finished.strftime(format),
        sent.strftime(format),
    );
    Some(json!({
        "role": "user",
        "content": content,
        "metadata": {
            "visibility": "hidden",
            "source": NOTICE_SOURCE,
            "message_source": NOTICE_SOURCE,
            "starts_work": false,
        },
    }))
}

pub(crate) fn is_notice(message: &Value) -> bool {
    message["metadata"]["visibility"] == "hidden"
        && message["metadata"]["message_source"] == NOTICE_SOURCE
}

pub(crate) fn input_start(messages: &[Value], user_index: usize) -> usize {
    user_index
        .checked_sub(1)
        .filter(|&index| is_notice(&messages[index]))
        .unwrap_or(user_index)
}
