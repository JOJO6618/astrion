//! Only preferences committed to the model's history advance its baseline.
use std::{fs, io, path::Path};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Asta, super::{RuntimeError, system_prompt::AstaPersonalization}};

pub(in crate::runtime) const BASELINE: &str = "asta_personalization_baseline";
pub(super) const FROZEN: &str = "asta_frozen_personalization";
pub(in crate::runtime) const INPUT: &str = "asta_personalization_at_send";
const SOURCE: &str = "personalization_change";

pub(super) fn read_config(data: &Path) -> io::Result<Value> {
    match fs::read(data.join("personalization.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Value::Object)
            .map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(json!({})),
        Err(error) => Err(error),
    }
}

pub(in crate::runtime) fn is_notice(message: &Value) -> bool {
    message["metadata"]["source"] == SOURCE && message["metadata"]["runtime_injected"] == true
}

/// Stage a delta and its new baseline together. The caller commits both beside the human input.
pub(in crate::runtime) fn notice(
    baseline: &mut Value,
    input: &Value,
) -> Result<Option<Value>, RuntimeError> {
    if baseline == input {
        return Ok(None);
    }
    let previous = AstaPersonalization::deserialize(&*baseline).ok();
    let current = AstaPersonalization::deserialize(input).map_err(RuntimeError::storage)?;
    let changes = describe_changes(previous.as_ref(), &current);
    *baseline = input.clone();
    if changes.is_empty() {
        return Ok(None);
    }
    Ok(Some(json!({
        "role":"user",
        "content": format!(
            "<astrion_event source=\"{SOURCE}\">\n用户更新了 Asta 的个性化设置。以下内容替换本对话对应的旧设置。请直接应用，继续处理接下来的真人消息。\n\n{changes}\n</astrion_event>"
        ),
        "metadata": {
            "source": SOURCE, "runtime_injected": true, "is_auto_generated": true,
            "visibility": "hidden", "starts_work": false,
        },
    })))
}

fn describe_changes(
    previous: Option<&AstaPersonalization>,
    current: &AstaPersonalization,
) -> String {
    let mut changes = Vec::new();
    match previous {
        Some(old) if old.name() != current.name() => changes.push(format!(
            "助手自称从「{}」改为「{}」。", old.name(), current.name(),
        )),
        None if current.active.is_none() => changes.push(format!("你介绍自己时使用的名字：{}", current.name())),
        _ => {}
    }
    match (previous.and_then(|old| old.active.as_ref()), &current.active) {
        (None, Some(_)) => return format!("个性化已启用，以下是当前全部设置。\n\n{}", current.render()),
        (old, None) if old.is_some() || previous.is_none() => changes.push(
            "共享个性化已关闭。清除此前的用户称呼、职业、语气、道德与成人内容偏好。".into(),
        ),
        (Some(old), Some(new)) => {
            for (label, before, after, default) in [
                ("用户称呼", &old.user_name, &new.user_name, "未设置"),
                ("职业", &old.profession, &new.profession, "未设置"),
                ("语气", &old.tone, &new.tone, "未设置"),
            ] {
                if before != after {
                    let before = if before.is_empty() { default } else { before };
                    let after = if after.is_empty() { default } else { after };
                    changes.push(format!("{label}从「{before}」改为「{after}」。"));
                }
            }
            if old.morality != new.morality {
                changes.push(new.morality.clone());
            }
            if old.adult_content != new.adult_content {
                changes.push(new.adult_content.clone());
            }
        }
        (_, None) => {}
    }
    if previous.is_none_or(|old| old.reply_language != current.reply_language) {
        changes.push(current.reply_language.clone());
    }
    changes.join("\n\n")
}

impl Asta {
    pub(super) fn manage_personalization(&self, args: &Value) -> Result<Value, String> {
        if args["action"] == "update" && args["field"] == "self_identify" {
            let name = args["value"].as_str().ok_or("个性化值必须是文本。")?;
            let mut state = self.state()?;
            let mut next = state.clone();
            next.settings.set_name(name)?;
            self.persist(&next)?;
            let result = json!({"success":true,"message":"Asta 名称已更新。",
                "updated_field":"self_identify","old_value":state.settings.name,"updated_value":next.settings.name});
            *state = next;
            return Ok(result);
        }
        let preferences = self.0.runtime.personalization.as_ref().ok_or("无法访问个人偏好。")?;
        let mut result = preferences.apply_model_tool(args).map_err(|error| error.to_string())?;
        if args["action"] == "read" && result["success"] == true {
            result["data"]["self_identify"] = json!(self.state()?.settings.name);
        }
        Ok(result)
    }
}
