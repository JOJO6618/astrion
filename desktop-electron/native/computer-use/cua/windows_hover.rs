//! Astrion's guarded extension to the Windows Cua move_cursor tool.
//! Runs on one blocking thread. Do not synthesize a press or restore the pointer.
use super::{check_lease, process};
use crate::input::{self, mouse};
use anyhow::{ensure, Result};
use cua_driver_core::{
    action_record::{ActionExecutionRecord, ActionTransport},
    delivery::background_unavailable_result,
    protocol::ToolResult,
};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use windows::Win32::{
    Foundation::{HWND, POINT, WPARAM},
    UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*},
};

fn coord(v: &Value) -> Result<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .ok_or_else(|| anyhow::anyhow!("invalid_point"))
}
fn point(v: &Value) -> Result<POINT> {
    Ok(POINT {
        x: coord(&v["x"])?,
        y: coord(&v["y"])?,
    })
}
fn owner(h: HWND, root: HWND, g: &Value) -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid != 0 && g["pid"] == pid && GetAncestor(h, GA_ROOT) == root
    }
}
fn check_cursor(g: &Value, expected: POINT) -> Result<()> {
    check_lease(g)?;
    let mut cursor = POINT::default();
    unsafe {
        GetCursorPos(&mut cursor)?;
        ensure!(
            [1, 2, 4, 5, 6]
                .iter()
                .all(|key| GetAsyncKeyState(*key) >= 0),
            "button_down"
        );
    }
    ensure!(
        cursor.x == expected.x && cursor.y == expected.y,
        "pointer_changed"
    );
    Ok(())
}
fn wait_until(until: Instant, g: &Value, expected: POINT) -> Result<()> {
    loop {
        check_cursor(g, expected)?;
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        std::thread::sleep(remaining.min(Duration::from_millis(12)));
    }
}
fn run(args: &Value) -> Result<ToolResult> {
    let g = &args["astrion_guard"];
    let to = point(args)?;
    let root = HWND(
        g["root"]
            .as_i64()
            .ok_or_else(|| anyhow::anyhow!("missing_root"))? as *mut _,
    );
    let real = args["delivery_mode"] == "foreground";
    let desktop = args["scope"] == "desktop";
    let motion = g["motion_ms"]
        .as_u64()
        .filter(|m| matches!(*m, 0 | 175))
        .ok_or_else(|| anyhow::anyhow!("invalid_motion"))?;
    let dwell = g["hover_ms"]
        .as_u64()
        .filter(|ms| *ms <= 5000)
        .ok_or_else(|| anyhow::anyhow!("invalid_hover"))?;
    let target = &g["points"][0];
    ensure!(
        target["x"] == args["x"]
            && target["y"] == args["y"]
            && target["pid"] == g["pid"]
            && target["root"] == g["root"],
        "invalid_hover_target"
    );
    ensure!(
        real || (!desktop && args["delivery_mode"] == "background"),
        "invalid_delivery"
    );
    ensure!(
        desktop || (args["pid"] == g["pid"] && args["window_id"] == g["root"]),
        "window_changed"
    );
    let mut expected = point(&g["cursor"])?;
    let start = if real { expected } else { point(&g["from"])? };
    let clip = &g["clip"];
    let (left, top, right, bottom) = (
        coord(&clip[0])?,
        coord(&clip[1])?,
        coord(&clip[2])?,
        coord(&clip[3])?,
    );
    let admitted = |p: POINT| {
        if !(left..right).contains(&p.x) || !(top..bottom).contains(&p.y) {
            return false;
        }
        if real {
            owner(unsafe { WindowFromPoint(p) }, root, g)
        } else {
            owner(mouse::deepest_child(root, p).0, root, g)
        }
    };
    check_cursor(g, expected)?;
    process(root, g)?;
    ensure!(admitted(to), "desktop_hit_changed");
    if let Some(msg) = input::post_message_blocked_by_uipi(root.0 as u64) {
        anyhow::bail!(msg);
    }
    if !real && mouse::non_client_move_resize_hit(root.0 as u64, to.x, to.y).is_some() {
        return Ok(background_unavailable_result(
            "Non-client hover needs a visible pointer",
            "background_unavailable",
            "non-client area",
            json!({}),
        ));
    }
    // Only enter the final contiguous part of the path inside the authorized surface.
    // Never send intermediate moves to another app or across a newly occluding window.
    let steps = if motion == 0 { 1 } else { 12 };
    let sample = |i: usize| {
        let t = i as f64 / steps as f64;
        let u = t * t * (3.0 - 2.0 * t);
        let lerp = |a: i32, b: i32| (a as f64 + (b as f64 - a as f64) * u).round() as i32;
        POINT {
            x: lerp(start.x, to.x),
            y: lerp(start.y, to.y),
        }
    };
    let first = (1..steps)
        .rev()
        .find(|i| !admitted(sample(*i)))
        .unwrap_or(0)
        + 1;
    let began = Instant::now();
    for i in first..=steps {
        wait_until(
            began + Duration::from_millis(motion * i as u64 / steps as u64),
            g,
            expected,
        )?;
        let p = sample(i);
        process(root, g)?;
        ensure!(
            unsafe { IsWindowVisible(root).as_bool() && !IsIconic(root).as_bool() } && admitted(p),
            "window_changed"
        );
        if real {
            ensure!(
                desktop || unsafe { GetForegroundWindow() } == root,
                "focus_changed"
            );
            ensure!(
                unsafe { WindowFromPoint(to) }.0 as i64 == target["hit"].as_i64().unwrap_or(0),
                "desktop_hit_changed"
            );
            check_cursor(g, expected)?;
            mouse::move_cursor_desktop(p.x, p.y)?;
            expected = p;
        } else {
            let (child, local) = mouse::deepest_child(root, p);
            ensure!(owner(child, root, g), "window_changed");
            check_cursor(g, expected)?;
            unsafe {
                PostMessageW(
                    Some(child),
                    WM_MOUSEMOVE,
                    WPARAM(0),
                    mouse::make_lparam(local.x, local.y),
                )?;
            }
        }
    }
    // A popup can legitimately become the hit window after arrival. Never move again.
    wait_until(Instant::now() + Duration::from_millis(dwell), g, expected)?;
    let transport = if real {
        ActionTransport::WindowsSetCursorPos
    } else {
        ActionTransport::WindowsPostMessage
    };
    Ok(ToolResult::text("Pointer move sent; observe the result.")
        .with_structured(json!({"real_pointer":real,"hover_ms":dwell,"motion_ms":motion,"effect":"unverifiable"}))
        .with_action_record(ActionExecutionRecord::cursor_move(transport, args)))
}

pub(crate) async fn invoke(args: Value) -> ToolResult {
    match tokio::task::spawn_blocking(move || run(&args)).await {
        Ok(Ok(result)) => result,
        Ok(Err(err)) => ToolResult::error(err.to_string()),
        Err(_) => ToolResult::error("hover_interrupted"),
    }
}
