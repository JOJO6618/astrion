//! Permit only the subset of Cua used for an approved, live high-integrity
//! window. Do not expose app launch, script, clipboard, file output or shell APIs.
use super::super::{desktop, inventory, Result};
use serde_json::Value;
use std::collections::HashSet;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

fn check_args(name: &str, args: &Value, target: &Value) -> Result<()> {
    let desktop = args["scope"] == "desktop";
    let fields: &[&str] = match name {
        "get_window_state" if !desktop => &[
            "include_accessibility_tree",
            "include_screenshot",
            "tree_format",
            "max_elements",
            "timeout_ms",
        ],
        "bring_to_front" if !desktop => &[],
        "select_text" if !desktop => &[
            "element_token",
            "text",
            "occurrence",
            "location",
            "length",
            "all",
            "astrion_guard",
        ],
        "move_cursor" => &["x", "y", "astrion_guard"],
        "click" => &[
            "element_token",
            "action",
            "capture_id",
            "x",
            "y",
            "count",
            "button",
            "modifier",
        ],
        "drag" => &[
            "from_x",
            "from_y",
            "to_x",
            "to_y",
            "button",
            "duration_ms",
            "steps",
        ],
        "scroll" => &["x", "y", "direction", "amount", "by", "element_token"],
        "type_text" => &["text", "literal", "element_token"],
        "press_key" => &["key", "modifiers"],
        "hotkey" if !desktop => &["keys"],
        "set_value" if !desktop => &["element_token", "value"],
        "invoke_menu" if !desktop => &["path"],
        _ => return Err("unsupported_admin_action".into()),
    };
    let binding = if desktop {
        ["scope", "astrion_guard"]
    } else {
        ["pid", "window_id"]
    };
    if args.as_object().ok_or("invalid_request")?.keys().any(|k| {
        !fields.contains(&k.as_str())
            && !binding.contains(&k.as_str())
            && k != "delivery_mode"
            && k != "session"
    }) || !args["session"]
        .as_str()
        .is_some_and(|v| v.starts_with("astrion-") && v.len() == 44)
    {
        return Err("invalid_admin_request".into());
    }
    if !target["pid"].is_u64() || !target["id"].is_i64() || !target["instance"].is_string() {
        return Err("missing_target".into());
    }
    if name == "select_text" {
        let g = &args["astrion_guard"];
        let ticks = target["instance"]
            .as_str()
            .and_then(|s| s.split(':').nth(1));
        if g["pid"] != target["pid"]
            || g["root"] != target["id"]
            || ticks.is_none()
            || g["ticks"].as_str() != ticks
        {
            return Err("invalid_selection_target".into());
        }
    }
    if name == "move_cursor" {
        let g = &args["astrion_guard"];
        let point = &g["points"][0];
        let ticks = target["instance"]
            .as_str()
            .and_then(|s| s.split(':').nth(1));
        if g["pid"] != target["pid"]
            || g["root"] != target["id"]
            || ticks.is_none()
            || g["ticks"].as_str() != ticks
            || !g["points"].as_array().is_some_and(|p| p.len() == 1)
            || point["pid"] != g["pid"]
            || point["root"] != g["root"]
            || !["x", "y"]
                .iter()
                .all(|k| args[*k].is_i64() && point[*k] == args[*k])
            || !matches!(
                args["delivery_mode"].as_str(),
                Some("foreground" | "background")
            )
            || !matches!(g["motion_ms"].as_u64(), Some(0 | 175))
            || !g["hover_ms"].as_u64().is_some_and(|ms| ms <= 5000)
        {
            return Err("invalid_hover_target".into());
        }
    }
    if desktop {
        let guard = &args["astrion_guard"];
        let points = guard["points"].as_array().ok_or("missing_guard")?;
        if guard["pid"] != target["pid"]
            || guard["root"] != target["id"]
            || args["delivery_mode"] != "foreground"
            || points
                .iter()
                .any(|p| p["root"] != target["id"] || p["pid"] != target["pid"])
            || points.len()
                != match name {
                    "drag" => 33,
                    "click" | "scroll" | "move_cursor" => 1,
                    _ => 0,
                }
        {
            return Err("desktop_target_changed".into());
        }
    } else if args["pid"] != target["pid"] || args["window_id"] != target["id"] {
        return Err("window_changed".into());
    }
    Ok(())
}

pub(super) fn validate(row: &mut Value, own: &HashSet<u32>) -> Result<()> {
    let method = row["method"].as_str().ok_or("invalid_request")?;
    match method {
        "initialize" | "tools/list" | "notifications/initialized" => return Ok(()),
        "tools/call" => (),
        _ => return Err("unsupported_admin_request".into()),
    }
    let target = row
        .as_object_mut()
        .ok_or("invalid_request")?
        .remove("target")
        .ok_or("missing_target")?;
    let args = &row["params"]["arguments"];
    check_args(
        row["params"]["name"].as_str().ok_or("invalid_request")?,
        args,
        &target,
    )?;
    if !desktop::ready() {
        return Err("desktop_unavailable".into());
    }
    let (window, process) = inventory::verify_window(&target, own)?;
    if !matches!(
        inventory::integrity_rid(process.handle),
        Some(0x3000..=0x3fff)
    ) {
        return Err("integrity_changed".into());
    }
    if args["scope"] == "desktop"
        && args["astrion_guard"]["points"]
            .as_array()
            .is_some_and(Vec::is_empty)
        && unsafe { GetForegroundWindow() } != window
    {
        return Err("desktop_focus_changed".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../../test/2026-12-20_WinHover/hover_admin.rs"]
mod hover_tests;
#[cfg(test)]
#[path = "../../../../../../test/2026-12-19_WinComputerPermissions/admin_requests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../../../test/2026-12-20_WinScriptSelection/admin_selection.rs"]
mod selection_tests;
