//! Timestamp automatic inputs once, at consumption, never on history replay.
use serde_json::{Value, json};

pub(crate) const PLAN_REPORT: &str = "asta_plan_report";
const SOURCE: &str = "current_time";

fn local_time(now: &jiff::Zoned) -> String {
    let day =
        ["日", "一", "二", "三", "四", "五", "六"][now.weekday().to_sunday_zero_offset() as usize];
    format!(
        "[系统通知|current_time]\n当前时间为 {} 星期{} {} (UTC{})",
        now.strftime("%Y-%m-%d"),
        day,
        now.strftime("%H:%M:%S"),
        now.strftime("%:z")
    )
}

pub(crate) fn model_message() -> Value {
    json!({"role":"user", "content":local_time(&jiff::Zoned::now()),
        "metadata":{"source":SOURCE,"message_source":SOURCE,"is_auto_generated":true,"visibility":"hidden","starts_work":false}})
}

pub(in crate::runtime) fn is_notice(message: &Value) -> bool {
    message["metadata"]["source"] == SOURCE
}

pub(in crate::runtime) fn before(message: &Value) -> Option<Value> {
    let meta = &message["metadata"];
    let source = meta["source"]
        .as_str()
        .or_else(|| meta["message_source"].as_str())?;
    match source {
        "schedule" | "dream" | "workspace_task" => (),
        "sub_agent" | "multi_agent_notice" => {
            // The host generates the report ID. Never classify by text quoted by a child.
            if !message["message_id"]
                .as_str()?
                .starts_with(&format!("{PLAN_REPORT}_"))
            {
                return None;
            }
        }
        _ => return None,
    }
    let mut time = model_message();
    time["metadata"] = json!({
        "visibility":"hidden", "source":SOURCE, "message_source":SOURCE,
        "starts_work":false, "runtime_injected":true, "is_auto_generated":true
    });
    Some(time)
}
