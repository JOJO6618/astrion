//! Source is supplied by the host. Never infer authority from a message's text.
use serde_json::{Value, json};

pub(crate) const RULES: &str = include_str!("../../prompts/message_origins.txt");
pub(crate) const INITIAL: &str = "initial_context";

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' | '\r' => out.push(ch),
            '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => out.push('\u{fffd}'),
            _ => out.push(ch),
        }
    }
    out
}

fn attr(text: &str) -> String {
    escape(text).replace('"', "&quot;").replace('\'', "&apos;")
}

/// Tag names are compile-time constants. All data is escaped once at the boundary.
pub(crate) fn block(tag: &'static str, text: &str) -> String {
    format!("<{tag}>\n{}\n</{tag}>", escape(text))
}

pub(crate) fn rules(file: &str, text: &str) -> String {
    format!(
        "<project_rules file=\"{}\">\n{}\n</project_rules>",
        attr(file),
        escape(text)
    )
}

pub(crate) fn event(source: &str, text: &str) -> String {
    let tag = match source {
        "compression_handoff" | "conversation_summary" => {
            return block("conversation_summary", text);
        }
        "media_paths" | "file_paths" => "attachment_info",
        "sub_agent" | "multi_agent_notice" | "agent_message" => "agent_message",
        "background_command" => "background_command",
        "goal_prompt" | "goal_update" | "goal_review" | "goal_recovery" => "goal_notice",
        "workflow" | "workflow_notice" => "workflow_notice",
        "schedule" => "scheduled_task",
        "delegated_task" | "asta_dispatch" => "delegated_task",
        "git_review" => "git_review",
        _ => "astrion_notice",
    };
    format!(
        "<{tag} source=\"{}\">\n{}\n</{tag}>",
        attr(source),
        escape(text)
    )
}

pub(crate) fn notice(source: &str, text: &str) -> Value {
    json!({"role":"user", "content":event(source, text)})
}

pub(crate) fn initial(sections: &[String]) -> Value {
    json!({"role":"user", "message_id":uuid::Uuid::new_v4().to_string(),
        "content":format!("<astrion_context>\n{}\n</astrion_context>", sections.join("\n")),
        "metadata":{"source":INITIAL,"message_source":INITIAL,"visibility":"hidden",
            "is_auto_generated":true,"starts_work":false}})
}

pub(crate) fn is_initial(row: &Value) -> bool {
    row["role"] == "user"
        && row["metadata"]["message_source"] == INITIAL
        && row["metadata"]["visibility"] == "hidden"
        && row["metadata"]["is_auto_generated"] == true
}

/// Keep physical sequence numbers stable when upgrading an older transcript.
pub(crate) fn install(doc: &mut Value, mut fresh: Value) {
    let rows = doc["messages"].as_array_mut().expect("validated history");
    if let Some(old) = rows.iter_mut().find(|m| is_initial(m)) {
        fresh["message_id"] = old["message_id"].clone();
        *old = fresh;
    } else {
        rows.push(fresh);
    }
    let count = rows.len();
    doc["metadata"]["total_messages"] = json!(count);
}

pub(crate) fn source(meta: &Value) -> &str {
    meta["source"]
        .as_str()
        .or_else(|| meta["message_source"].as_str())
        .filter(|source| !source.is_empty())
        .unwrap_or_else(|| {
            if meta["is_auto_generated"] == true
                || meta["runtime_injected"] == true
                || meta["hidden"] == true
                || meta["starts_work"] == false
                || matches!(
                    meta["visibility"].as_str(),
                    Some("hidden" | "internal" | "compact")
                )
            {
                "runtime_notice"
            } else {
                "user"
            }
        })
}

pub(crate) fn human(source: &str) -> bool {
    matches!(
        source,
        "user" | "presend" | "user_input" | "human" | "manual" | "asta_human" | "quick_entry"
    )
}

#[cfg(test)]
#[path = "../../test/2026-12-22_消息来源与工具媒体/origins.rs"]
mod tests;
