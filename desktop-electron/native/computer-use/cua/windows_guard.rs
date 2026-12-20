//! Private binding supplied by the Electron controller, never by a model tool.
use anyhow::{ensure, Result};
use serde_json::Value;
use std::cell::RefCell;
use windows::Win32::{
    Foundation::{CloseHandle, FILETIME, HWND, POINT},
    System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*},
};

thread_local! { static BINDING: RefCell<Option<Value>> = const { RefCell::new(None) }; }

pub(crate) struct Lease;
impl Drop for Lease {
    fn drop(&mut self) {
        BINDING.with(|b| b.replace(None));
    }
}

pub(crate) fn bind(value: Value, point: Option<(i32, i32)>) -> Result<Lease> {
    ensure!(value.is_object(), "desktop_binding_required");
    let lease = Lease;
    BINDING.with(|b| b.replace(Some(value)));
    verify(point, false)?;
    Ok(lease)
}

pub(crate) fn active() -> bool {
    BINDING.with(|b| b.borrow().is_some())
}

fn process(h: HWND, expected: &Value) -> Result<()> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        ensure!(
            pid != 0 && expected["pid"] == pid && expected["root"] == h.0 as i64,
            "desktop_target_changed"
        );
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let mut created = FILETIME::default();
        let times = GetProcessTimes(
            handle,
            &mut created,
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut FILETIME::default(),
        );
        let _ = CloseHandle(handle);
        times?;
        let ticks = format!(
            "{:08x}{:08x}",
            created.dwHighDateTime, created.dwLowDateTime
        );
        ensure!(
            expected["ticks"].as_str() == Some(ticks.as_str()),
            "desktop_instance_changed"
        );
    }
    Ok(())
}

#[path = "windows_hover.rs"]
pub(crate) mod hover;

fn check_lease(g: &Value) -> Result<()> {
    // The controller removes this empty, per-dispatch directory on abort. In
    // particular, allow Cua's drag loop to send button-up before it exits.
    let lease = g["lease"].as_str().unwrap_or_default();
    ensure!(
        lease.len() == 32 && lease.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid_input_lease"
    );
    let root = std::env::var_os("ASTRION_INPUT_TMP")
        .ok_or_else(|| anyhow::anyhow!("missing_input_root"))?;
    ensure!(
        std::path::PathBuf::from(root)
            .join(format!("astrion-input-{lease}"))
            .is_dir(),
        "user_in_control"
    );
    ensure!(unsafe { GetAsyncKeyState(27) } >= 0, "user_in_control");
    Ok(())
}

pub(crate) fn verify_selection(g: &Value, root: HWND) -> Result<()> {
    check_lease(g)?;
    process(root, g)?;
    let mut cursor = POINT::default();
    unsafe {
        GetCursorPos(&mut cursor)?;
        ensure!(
            IsWindowVisible(root).as_bool() && !IsIconic(root).as_bool(),
            "window_changed"
        );
    }
    Ok(())
}

pub(crate) fn verify(point: Option<(i32, i32)>, moved: bool) -> Result<()> {
    BINDING.with(|b| unsafe {
        let slot = b.borrow();
        let Some(g) = slot.as_ref() else {
            return Ok(());
        };
        check_lease(g)?;
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor)?;
        let front = GetForegroundWindow();
        if let Some((x, y)) = point {
            let hit = WindowFromPoint(POINT { x, y });
            let root = GetAncestor(hit, GA_ROOT);
            let expected = g["points"]
                .as_array()
                .and_then(|rows| rows.iter().find(|p| p["x"] == x && p["y"] == y));
            let p = expected.ok_or_else(|| anyhow::anyhow!("desktop_point_changed"))?;
            ensure!(p["hit"] == hit.0 as i64, "desktop_hit_changed");
            process(root, p)?;
            if moved {
                ensure!(cursor.x == x && cursor.y == y, "pointer_changed");
            }
        } else {
            process(front, g)?;
            let mut focus = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(0, &mut focus)?;
            ensure!(
                !focus.hwndFocus.0.is_null() && g["focus"] == focus.hwndFocus.0 as i64,
                "desktop_focus_changed"
            );
        }
        Ok(())
    })
}

pub(crate) fn shell(hwnd: HWND) -> bool {
    use windows::core::w;
    unsafe {
        let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), None) else {
            return false;
        };
        let desktop = GetShellWindow();
        let mut shell_pid = 0;
        let mut target_pid = 0;
        GetWindowThreadProcessId(desktop, Some(&mut shell_pid));
        GetWindowThreadProcessId(hwnd, Some(&mut target_pid));
        let mut name = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut name).max(0) as usize;
        shell_pid != 0
            && shell_pid == target_pid
            && (hwnd == tray
                || hwnd == desktop
                || String::from_utf16_lossy(&name[..n]) == "Shell_SecondaryTrayWnd")
    }
}
