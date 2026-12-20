//! One scoped request per process. Handles, PIDs and instance keys never come from the model.
mod capture;
mod desktop;
pub(crate) mod elevation;
mod inventory;
use inventory::{bounds, hwnd, pid, protected, snapshot, verify_process, verify_window};
use serde_json::{json, Value};
use std::io::{self, BufRead};
use windows::{
    core::PWSTR,
    Win32::{
        Foundation::*,
        System::{DataExchange::GetClipboardSequenceNumber, RemoteDesktop::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
};

type Result<T> = std::result::Result<T, String>;

pub fn run() -> Result<()> {
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|_| "request_io")?;
    let req: Value = serde_json::from_str(&line).map_err(|_| "invalid_request")?;
    match execute(&req) {
        Ok(Value::Null) => (),
        Ok(value) => println!("{value}"),
        Err(code) => println!("{}", json!({"error": code})),
    }
    Ok(())
}

fn unlocked() -> bool {
    let mut data = PWSTR::null();
    let mut len = 0;
    unsafe {
        if WTSQuerySessionInformationW(
            None,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut data,
            &mut len,
        )
        .is_err()
            || data.is_null()
        {
            return false;
        }
        let result = if len as usize >= size_of::<WTSINFOEXW>() {
            let status = &*data.0.cast::<WTSINFOEXW>();
            status.Level == 1
                && status.Data.WTSInfoExLevel1.SessionState == WTSActive
                && status.Data.WTSInfoExLevel1.SessionFlags == 1
        } else {
            false
        };
        WTSFreeMemory(data.0.cast());
        result
    }
}

fn execute(req: &Value) -> Result<Value> {
    let op = req["op"].as_str().ok_or("invalid_request")?;
    let own = protected(req)?;
    match op {
        "inventory" => return snapshot(&own),
        "presence" => return inventory::presence(req, &own),
        "status" => {
            // Both paths use the same WinRT class. Do not tear down its apartment and
            // call a cached activation factory again in this one-shot process.
            let capture = capture::supported();
            // This helper and the script host inherit the same Electron process token.
            let script_allowed = inventory::integrity_rid(unsafe { GetCurrentProcess() })
                .is_some_and(|rid| rid < 0x3000);
            return Ok(json!({
                "platform":"windows", "unlocked":unlocked(), "desktop_ready":desktop::ready(),
                "window_capture":capture, "display_capture":capture, "virtual_display":false,
                "run_script":script_allowed, "delivery":"prefer_background"
            }));
        }
        "pasteboard" => {
            use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
            let types: Vec<_> = [(13, "text"), (8, "image"), (15, "files")]
                .into_iter()
                .filter_map(|(id, kind)| {
                    unsafe { IsClipboardFormatAvailable(id) }.ok().map(|_| kind)
                })
                .collect();
            return Ok(json!({"changeCount":unsafe {GetClipboardSequenceNumber()},"types":types}));
        }
        "desktop_probe" => return desktop::probe(req, &own),
        "stream" | "capture" | "recognize" => return capture::handle(req, &own),
        "check_app" | "window_ids" | "window_membership" | "quit_app" | "force_quit_app" => {
            let proc = verify_process(req, &own, op == "force_quit_app")?;
            let ids = inventory::application_windows(proc.id, &own)?;
            if op == "window_ids" {
                let rows: Vec<_> = ids
                    .iter()
                    .map(|id| json!({"id":id,"minimized":unsafe {IsIconic(hwnd(*id)).as_bool()}}))
                    .collect();
                return Ok(json!({"windows":rows}));
            }
            if op == "window_membership" {
                return Ok(json!({"ids":ids}));
            }
            let allowed = req["allowed"].as_array().ok_or("missing_scope")?;
            if ids.len() != allowed.len() || ids.iter().any(|id| !allowed.contains(&json!(id))) {
                return Err("application_windows_changed".into());
            }
            if op == "force_quit_app" {
                unsafe { TerminateProcess(proc.handle, 1) }.map_err(|_| "quit_failed")?;
            } else if op == "quit_app" {
                for id in ids {
                    if pid(hwnd(id)) != proc.id {
                        return Err("window_changed".into());
                    }
                    unsafe { PostMessageW(Some(hwnd(id)), WM_CLOSE, WPARAM(0), LPARAM(0)) }
                        .map_err(|_| "quit_failed")?;
                }
            }
            return Ok(json!({"verified":true}));
        }
        _ => (),
    }
    let (win, _process) = verify_window(req, &own)?;
    let actual = bounds(win)?;
    let minimized = unsafe { IsIconic(win).as_bool() };
    let front = unsafe { GetForegroundWindow() };
    if matches!(op, "inspect" | "check_target") {
        let mut hit = !minimized;
        let mut hit_id = None;
        if req.get("x").is_some() || req.get("y").is_some() {
            let coord = |k: &str| {
                req[k]
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or("invalid_point")
            };
            let point = POINT {
                x: coord("x")?,
                y: coord("y")?,
            };
            let child = unsafe { WindowFromPoint(point) };
            hit &= unsafe { GetAncestor(child, GA_ROOT) == win };
            if hit { hit_id = Some(child.0 as i64); }
        }
        let mut value = json!({"foreground":front==win,"minimized":minimized,"bounds":actual,
            "maximized":unsafe{IsZoomed(win).as_bool()},"hit":hit,"hit_id":hit_id,"unlocked":desktop::ready()});
        if op == "inspect" {
            value["windows"] = json!(inventory::application_windows(pid(win), &own)?);
        }
        return Ok(value);
    }
    unsafe {
        match op {
            "activate" => {
                if !unlocked() || !SetForegroundWindow(win).as_bool() {
                    return Err("activation_failed".into());
                }
            }
            "restore" | "minimize" | "maximize" => {
                let cmd = match op {
                    "restore" => SW_RESTORE,
                    "minimize" => SW_MINIMIZE,
                    _ => SW_MAXIMIZE,
                };
                let _ = ShowWindowAsync(win, cmd);
            }
            "close" => PostMessageW(Some(win), WM_CLOSE, WPARAM(0), LPARAM(0))
                .map_err(|_| "close_failed")?,
            _ => return Err("unsupported_action".into()),
        }
    }
    Ok(json!({"requested":true}))
}
