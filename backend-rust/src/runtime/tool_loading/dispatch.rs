//! Decode only the dispatch envelope. Strings inside a native argument object are data.
use super::{CALL, State, blocked, failure};
use serde_json::Value;

pub(crate) fn unpack(envelope: &Value) -> Result<Value, String> {
    let mut args = match &envelope["arguments"] {
        Value::Object(fields) => fields.clone(),
        Value::String(text) => {
            let text = text.trim();
            let json = if text.starts_with("```") {
                let (opening, body) = text
                    .split_once('\n')
                    .ok_or("arguments 需要完整的 JSON 代码块。")?;
                if !matches!(
                    opening.trim_end().to_ascii_lowercase().as_str(),
                    "```" | "```json"
                ) {
                    return Err("arguments 只接受 JSON 代码块。".into());
                }
                body.trim_end()
                    .strip_suffix("```")
                    .ok_or("arguments 代码块缺少结束围栏。")?
                    .trim()
            } else {
                text
            };
            serde_json::from_str(json).map_err(|e| format!("arguments 需要一个 JSON 对象：{e}"))?
        }
        _ => return Err("arguments 需要一个 JSON 对象。".into()),
    };
    // MCP owns its entire argument schema, including any business field named intent.
    if !envelope["tool_name"].as_str().is_some_and(crate::mcp::is_tool) {
        args.shift_remove("intent");
        if let Some(intent) = envelope["intent"].as_str() {
            args.insert("intent".into(), intent.into());
        }
    }
    Ok(Value::Object(args))
}

pub(in crate::runtime) fn resolve(
    state: Option<&State>,
    complete: &[Value],
    target: &str,
    envelope: &Value,
) -> Result<Value, Value> {
    // Every complete definition is injected natively unless State::schemas hides it.
    let hidden = state.filter(|state| state.hidden(target));
    if let Some(state) = hidden {
        if state.pending(target) {
            return Err(blocked(target));
        }
        if !state.indirect(target) {
            return Err(failure("当前会话请按名称直接调用已加载工具。"));
        }
    }
    let spec = complete
        .iter()
        .find(|s| super::name(s) == Some(target))
        .ok_or_else(|| failure("该工具当前不可用。"))?;
    let mut args = unpack(envelope).map_err(|e| failure(&e))?;
    let schema = &spec["function"]["parameters"];
    if hidden.is_none() {
        // Native calls already have their own validator. Preserve native business arguments.
        if !crate::mcp::is_tool(target) && schema["properties"].get("intent").is_none() {
            args.as_object_mut().expect("unpack returns an object").shift_remove("intent");
        }
        return Ok(args);
    }
    // The native Responses adapter omits optional top-level null fields.
    let fields = args.as_object_mut().expect("unpack returns an object");
    fields.retain(|key, value| {
        !value.is_null()
            || schema["required"]
                .as_array()
                .is_some_and(|r| r.iter().any(|v| v == key))
    });
    if schema["properties"].get("intent").is_none() {
        fields.shift_remove("intent");
    }
    validate_shape(schema, &args, "arguments").map_err(|e| failure(&e))?;
    Ok(args)
}

// Shared by deferred tools and browser actions. Domain-specific validation
// and all permission checks still run in the native execution path.
pub(in crate::runtime) fn validate_shape(schema: &Value, value: &Value, path: &str) -> Result<(), String> {
    if let Some(choices) = schema["anyOf"].as_array() {
        if choices
            .iter()
            .any(|s| validate_shape(s, value, path).is_ok())
        {
            return Ok(());
        }
        return Err(format!("{path} 与加载的参数定义中的任何一种结构都不匹配。"));
    }
    let matches_type = |kind: &str| match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "null" => value.is_null(),
        _ => true,
    };
    if let Some(kind) = schema["type"].as_str()
        && !matches_type(kind)
    {
        return Err(format!("{path} 需要 {kind} 类型。"));
    }
    if let Some(kinds) = schema["type"].as_array()
        && !kinds.iter().filter_map(Value::as_str).any(matches_type)
    {
        return Err(format!("{path} 需要 {} 类型。", schema["type"]));
    }
    if let Some(options) = schema["enum"].as_array()
        && !options.contains(value)
    {
        return Err(format!("{path} 不在允许值 {} 中。", schema["enum"]));
    }
    if let Some(fields) = value.as_object() {
        for key in schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !fields.contains_key(key) {
                return Err(format!("缺少必需参数 {path}.{key}。"));
            }
        }
        for (key, field) in fields {
            if let Some(child) = schema["properties"].get(key) {
                validate_shape(child, field, &format!("{path}.{key}"))?;
            } else if schema["additionalProperties"] == false {
                return Err(format!("未知参数 {path}.{key}。"));
            }
        }
    }
    if let (Some(items), Some(item_schema)) = (value.as_array(), schema.get("items")) {
        for (i, item) in items.iter().enumerate() {
            validate_shape(item_schema, item, &format!("{path}[{i}]"))?;
        }
    }
    Ok(())
}

pub(in crate::runtime) fn direct_error(state: Option<&State>, name: &str) -> Option<Value> {
    let state = state.filter(|s| s.indirect(name))?;
    Some(if state.pending(name) {
        blocked(name)
    } else {
        failure(&format!("请通过 {CALL} 调用已加载的工具 {name}。"))
    })
}

/// Project only the detached UI copy. Provider replay must retain its original envelope and ID.
pub(crate) fn project_calls_for_display(message: &mut Value) {
    let Some(calls) = message.get_mut("tool_calls").and_then(Value::as_array_mut) else {
        return;
    };
    for call in calls {
        let Some(function) = call.get_mut("function") else {
            continue;
        };
        if let Some(projected) = display_function(function) {
            *function = projected;
        }
    }
}

pub(in crate::runtime) fn display_function(function: &Value) -> Option<Value> {
    use crate::runtime::native_browser::protocol as browser;
    if function["name"] != CALL && function["name"] != browser::NAME {
        return None;
    }
    let stored = &function["arguments"];
    let decoded;
    let envelope = if let Some(text) = stored.as_str() {
        decoded = serde_json::from_str::<Value>(text).ok()?;
        &decoded
    } else {
        stored
    };
    let mut projected = function.clone();
    let target = if function["name"] == CALL {
        envelope["tool_name"].as_str().filter(|s| !s.is_empty())?
    } else {
        browser::NAME
    };
    if target == browser::NAME {
        let nested;
        let request = if function["name"] == CALL {
            nested = unpack(envelope).ok()?;
            &nested
        } else { envelope };
        let (name, args) = browser::resolve(request).ok()?;
        projected["name"] = name.into();
        projected["arguments"] = args.to_string().into();
        return Some(projected);
    }
    projected["name"] = target.into();
    if let Ok(args) = unpack(envelope) {
        projected["arguments"] = args.to_string().into();
    }
    Some(projected)
}
