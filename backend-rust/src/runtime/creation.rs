//! The same creation defaults and validation serve manual and delegated conversations.
use serde_json::{Map,Value,json};
use crate::catalog::Catalog;
use super::RuntimeError;
const PERMISSIONS:&[&str]=&["readonly","approval","auto_approval","unrestricted"];
const EXECUTION:&[&str]=&["sandbox","direct"];
fn invalid(message:impl Into<String>)->RuntimeError{RuntimeError::new(400,message)}
fn storage(error:std::io::Error)->RuntimeError{RuntimeError::new(500,error.to_string())}

pub fn agent_creation_metadata(
    settings: &Value,
    preferences: Value,
    catalog: &Catalog,
    policy: &Value,
) -> Result<Map<String, Value>, RuntimeError> {
    let Some(input) = settings.as_object() else {
        return Err(invalid("Complete new conversation settings are required"));
    };
    let Value::Object(mut metadata) = preferences else {
        return Err(storage(std::io::Error::other(
            "Invalid creation preferences",
        )));
    };
    for (key, allowed) in [
        ("work_mode", &["plan", "ask", "execute"][..]),
        ("permission_mode", PERMISSIONS),
        ("execution_mode", EXECUTION),
        ("network_permission", &["restricted", "full", "none"]),
        ("run_mode", &["fast", "thinking"]),
    ] {
        if !settings[key].as_str().is_some_and(|v| allowed.contains(&v)) {
            return Err(invalid(format!("Invalid {key}")));
        }
        metadata.insert(key.into(), settings[key].clone());
    }
    if settings["thinking_mode"].as_bool() != Some(settings["run_mode"] == "thinking") {
        return Err(invalid("thinking_mode does not match run_mode"));
    }
    if settings["work_mode"] == "plan" && settings["permission_mode"] != "readonly"
        || settings["permission_mode"] == "readonly" && settings["execution_mode"] != "sandbox"
    {
        return Err(invalid(
            "Conversation settings violate plan or permission sandbox rules",
        ));
    }
    if !input.contains_key("reasoning_effort")
        || !(settings["reasoning_effort"].is_null()
            || matches!(
                settings["reasoning_effort"].as_str(),
                Some("low" | "medium" | "high" | "xhigh" | "max")
            ))
    {
        return Err(invalid("Invalid reasoning_effort"));
    }
    let models = catalog.models_response();
    let profiles = models["items"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let profile = profiles
        .iter()
        .find(|p| p["model_key"] == settings["model_key"])
        .ok_or_else(|| {
            invalid(if profiles.is_empty() {
                "尚未配置任何模型，请先在设置页的「提供商」中添加"
            } else {
                "Selected model is unavailable"
            })
        })?;
    if profile["thinking_only"] == true && settings["run_mode"] != "thinking"
        || profile["fast_only"] == true && settings["run_mode"] != "fast"
    {
        return Err(invalid(
            "Selected model does not support the requested thinking mode",
        ));
    }
    if policy["disabled_models"]
        .as_array()
        .is_some_and(|keys| keys.contains(&settings["model_key"]))
    {
        return Err(RuntimeError {
            status: 403,
            message: "Selected model is disabled by administrator policy".into(),
        });
    }
    for key in ["thinking_mode", "model_key", "reasoning_effort"] {
        metadata.insert(key.into(), settings[key].clone());
    }
    metadata.insert(
        "chatgpt_fast_mode".into(),
        json!(match input.get("chatgpt_fast_mode") {
            Some(v) => v
                .as_bool()
                .ok_or_else(|| invalid("ChatGPT fast mode must be a boolean"))?,
            None => false,
        }),
    );
    if !settings["browser_tools"].is_null() {
        metadata.insert(
            "browser_tools_enabled".into(),
            json!(
                settings["browser_tools"]
                    .as_bool()
                    .ok_or_else(|| invalid("Invalid browser_tools"))?
            ),
        );
    }
    if let Some(ticket) = settings["computer_use_draft"].as_str().filter(|s| s.len() <= 64) {
        metadata.insert("computer_use_draft".into(), json!(ticket));
    }
    if input.get("restore_modes").is_some_and(|r| !r.is_object()) {
        return Err(invalid("Invalid restore_modes"));
    }
    for (key, allowed) in [
        ("pre_plan_permission_mode", PERMISSIONS),
        ("pre_plan_execution_mode", EXECUTION),
        ("pre_readonly_execution_mode", EXECUTION),
    ] {
        let value = &settings["restore_modes"][key];
        if !value.is_null() && !value.as_str().is_some_and(|v| allowed.contains(&v)) {
            return Err(invalid(format!("Invalid {key}")));
        }
        metadata.insert(key.into(), value.clone());
    }
    metadata.insert("pending_network_permission".into(), Value::Null);
    Ok(metadata)
}
