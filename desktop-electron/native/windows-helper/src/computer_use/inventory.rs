use super::{json, Result, Value};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
use windows::{
    core::{BOOL, PCWSTR, PWSTR},
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{Diagnostics::ToolHelp::*, Threading::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
};

pub(super) fn hwnd(id: i64) -> HWND {
    HWND(id as _)
}
pub(super) fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}

pub(super) fn protected(req: &Value) -> Result<HashSet<u32>> {
    let mut ids = HashSet::from([std::process::id()]);
    for id in req["protected_pids"]
        .as_array()
        .ok_or("host_identity_required")?
    {
        ids.insert(
            id.as_u64()
                .and_then(|p| u32::try_from(p).ok())
                .filter(|n| *n > 0)
                .ok_or("invalid_host")?,
        );
    }
    if ids.len() < 2 {
        return Err("host_identity_required".into());
    }
    // Catch helper processes started between Electron's metrics snapshot and enumeration.
    // Do not hide arbitrary user apps launched by the executor.
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|_| "process_snapshot_failed")?;
        let mut row = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(handle, &mut row);
        while next.is_ok() {
            if row.th32ProcessID == std::process::id() {
                ids.insert(row.th32ParentProcessID);
            }
            if ids.contains(&row.th32ParentProcessID) {
                let name = String::from_utf16_lossy(
                    row.szExeFile.split(|n| *n == 0).next().unwrap_or_default(),
                )
                .to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "cua-driver-uia.exe"
                        | "cua-cursor-theme.exe"
                        | "astrion-windows-helper.exe"
                        | "astrion-headless.exe"
                ) {
                    ids.insert(row.th32ProcessID);
                }
            }
            next = Process32NextW(handle, &mut row);
        }
        let _ = CloseHandle(handle);
    }
    Ok(ids)
}

pub(super) struct Process {
    pub handle: HANDLE,
    pub id: u32,
    pub(super) instance: String,
    started_ms: u64,
    path: String,
}
impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}
// The embedded Cua process and this helper inherit the same Electron token.
// Unknown integrity is kept distinct from a measured mismatch. Cua checks again at dispatch.
pub(super) fn integrity_rid(process: HANDLE) -> Option<u32> {
    use windows::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    let mut token = HANDLE::default();
    // Aligned storage for TOKEN_MANDATORY_LABEL and the attached Windows SID.
    let mut buffer = [0usize; 32];
    let mut used = 0;
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let result = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            std::mem::size_of_val(&buffer) as u32,
            &mut used,
        );
        let _ = CloseHandle(token);
        result.ok()?;
        if (used as usize) < size_of::<TOKEN_MANDATORY_LABEL>() {
            return None;
        }
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        if sid.0.is_null() {
            return None;
        }
        let count = *GetSidSubAuthorityCount(sid).as_ref()?;
        GetSidSubAuthority(sid, u32::from(count.checked_sub(1)?))
            .as_ref()
            .copied()
    }
}

impl Process {
    fn open(id: u32, terminate: bool) -> Result<Self> {
        let mut rights = PROCESS_QUERY_LIMITED_INFORMATION;
        if terminate {
            rights |= PROCESS_TERMINATE;
        }
        let handle =
            unsafe { OpenProcess(rights, false, id) }.map_err(|_| "application_unavailable")?;
        let mut proc = Self {
            handle,
            id,
            instance: String::new(),
            started_ms: 0,
            path: String::new(),
        };
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let mut start = FILETIME::default();
        unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut len,
            )
            .map_err(|_| "application_path_unavailable")?;
            GetProcessTimes(
                handle,
                &mut start,
                &mut FILETIME::default(),
                &mut FILETIME::default(),
                &mut FILETIME::default(),
            )
            .map_err(|_| "application_changed")?;
        }
        proc.path = String::from_utf16(&path[..len as usize])
            .map_err(|_| "application_path_unavailable")?;
        let ticks = (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime);
        proc.started_ms = (ticks / 10_000).saturating_sub(11_644_473_600_000);
        proc.instance = format!(
            "{id}:{:08x}{:08x}:{}",
            start.dwHighDateTime, start.dwLowDateTime, proc.path
        );
        Ok(proc)
    }
    fn app(&self, front: u32) -> Value {
        let path = Path::new(&self.path);
        use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let aumid = unsafe {
            GetApplicationUserModelId(self.handle, &mut size, Some(PWSTR(buf.as_mut_ptr())))
        }
        .is_ok()
        .then(|| String::from_utf16_lossy(buf.split(|v| *v == 0).next().unwrap_or_default()));
        json!({"started_ms":self.started_ms,"aumid":aumid,"instance":self.instance,"pid":self.id,"name":path.file_stem().and_then(|s|s.to_str()),"bundle":path.file_name().and_then(|s|s.to_str()).unwrap_or_default().to_lowercase(),"path":self.path,"known":true,"front":self.id==front,"hidden":false})
    }
}

fn external(h: HWND, own: &HashSet<u32>) -> bool {
    let mut cursor = h;
    for _ in 0..32 {
        let p = pid(cursor);
        if p == 0 || own.contains(&p) {
            return false;
        }
        match unsafe { GetWindow(cursor, GW_OWNER) } {
            Ok(parent) if !parent.is_invalid() => cursor = parent,
            _ => return true,
        }
    }
    false
}
pub(super) fn verify_process(req: &Value, own: &HashSet<u32>, terminate: bool) -> Result<Process> {
    let id = req["pid"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .ok_or("invalid_pid")?;
    if own.contains(&id) {
        return Err("self_window".into());
    }
    let p = Process::open(id, terminate)?;
    if req["instance"] != p.instance {
        return Err("application_changed".into());
    }
    Ok(p)
}
pub(super) fn verify_window(req: &Value, own: &HashSet<u32>) -> Result<(HWND, Process)> {
    let h = hwnd(req["id"].as_i64().ok_or("invalid_window")?);
    let p = verify_process(req, own, false)?;
    let mut cloaked = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
    }
    if cloaked != 0
        || pid(h) != p.id
        || !unsafe { IsWindowVisible(h).as_bool() && GetAncestor(h, GA_ROOT) == h }
    {
        return Err("window_changed".into());
    }
    if !external(h, own) {
        return Err("self_window".into());
    }
    Ok((h, p))
}
fn rect(r: RECT) -> Value {
    json!({"x":r.left,"y":r.top,"width":r.right-r.left,"height":r.bottom-r.top})
}
pub(super) fn bounds(h: HWND) -> Result<Value> {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(
            h,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut r as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
        .is_err()
        {
            GetWindowRect(h, &mut r).map_err(|_| "window_changed")?;
        }
    }
    if r.right <= r.left || r.bottom <= r.top {
        return Err("invalid_bounds".into());
    }
    Ok(rect(r))
}
unsafe extern "system" fn collect(h: HWND, param: LPARAM) -> BOOL {
    if IsWindowVisible(h).as_bool() {
        (*(param.0 as *mut Vec<HWND>)).push(h);
    }
    BOOL(1)
}
fn handles() -> Result<Vec<HWND>> {
    let mut items = Vec::new();
    unsafe { EnumWindows(Some(collect), LPARAM(&mut items as *mut _ as isize)) }
        .map_err(|_| "inventory_failed")?;
    Ok(items)
}
pub(super) fn application_windows(id: u32, own: &HashSet<u32>) -> Result<Vec<i64>> {
    let mut ids = Vec::new();
    for h in handles()?.into_iter().filter(|h| pid(*h) == id) {
        if !external(h, own) {
            return Err("self_window".into());
        }
        if bounds(h).is_ok() {
            ids.push(h.0 as i64);
        }
    }
    Ok(ids)
}
unsafe extern "system" fn monitor(h: HMONITOR, _: HDC, _: *mut RECT, param: LPARAM) -> BOOL {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(h, &mut info.monitorInfo).as_bool() {
        let name =
            String::from_utf16_lossy(info.szDevice.split(|n| *n == 0).next().unwrap_or_default());
        // The GDI display number is reusable. Bind saved desktop grants to the
        // monitor interfaces too, without exposing their paths to the renderer.
        let mut interfaces = Vec::new();
        for index in 0..32 {
            let mut device = DISPLAY_DEVICEW {
                cb: size_of::<DISPLAY_DEVICEW>() as u32,
                ..Default::default()
            };
            if !EnumDisplayDevicesW(PCWSTR(info.szDevice.as_ptr()), index, &mut device, 1).as_bool()
            {
                break;
            }
            let id = String::from_utf16_lossy(
                device
                    .DeviceID
                    .split(|n| *n == 0)
                    .next()
                    .unwrap_or_default(),
            );
            if !id.is_empty() && device.StateFlags.0 & 1 != 0 {
                interfaces.push(id);
            }
        }
        interfaces.sort();
        let mut dpi = 96;
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dpi, &mut 96);
        let r = info.monitorInfo.rcMonitor;
        (*(param.0 as *mut Vec<Value>)).push(json!({"id":h.0 as i64,"uuid":name,"interfaces":interfaces,"name":name,"primary":info.monitorInfo.dwFlags & 1 !=0,"bounds":rect(r),"work":rect(info.monitorInfo.rcWork),"pixel_width":r.right-r.left,"pixel_height":r.bottom-r.top,"scale":dpi as f64/96.0}));
    }
    BOOL(1)
}
// Presence is evidence only. Never derive a control grant or window ownership here.
pub(super) fn presence(req: &Value, own: &HashSet<u32>) -> Result<Value> {
    let targets = req["targets"]
        .as_array()
        .filter(|v| v.len() <= 100)
        .ok_or("invalid_targets")?;
    let mut running = vec![false; targets.len()];
    let mut related = Vec::new();
    let parent = req["parent"].as_u64().filter(|p| *p > 0);
    let since = req["since"].as_u64().unwrap_or(u64::MAX);
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)
            .map_err(|_| "process_snapshot_failed")?;
        let mut row = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut next = Process32FirstW(handle, &mut row);
        while next.is_ok() {
            let pid = row.th32ProcessID;
            if !own.contains(&pid) {
                let name = String::from_utf16_lossy(
                    row.szExeFile.split(|n| *n == 0).next().unwrap_or_default(),
                );
                let child = parent == Some(row.th32ParentProcessID as u64);
                if child
                    || targets.iter().any(|t| {
                        t["exe"]
                            .as_str()
                            .is_some_and(|v| v.eq_ignore_ascii_case(&name))
                    })
                {
                    if let Ok(proc) = Process::open(pid, false) {
                        if child && proc.started_ms >= since {
                            related.push(proc.instance.clone());
                        }
                        for (i, t) in targets.iter().enumerate() {
                            running[i] |= t["path"]
                                .as_str()
                                .is_some_and(|v| v.eq_ignore_ascii_case(&proc.path))
                                || t["aumid"].is_string() && proc.app(0)["aumid"] == t["aumid"];
                        }
                    }
                }
            }
            next = Process32NextW(handle, &mut row);
        }
        let _ = CloseHandle(handle);
    }
    Ok(json!({"running":running,"related":related}))
}

pub(super) fn snapshot(own: &HashSet<u32>) -> Result<Value> {
    let own_integrity = integrity_rid(unsafe { GetCurrentProcess() });
    let mut screens: Vec<Value> = Vec::new();
    let mut cursor = POINT::default();
    let has_cursor;
    let front = unsafe { GetForegroundWindow() };
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(monitor),
            LPARAM(&mut screens as *mut _ as isize),
        )
        .ok()
        .map_err(|_| "screens_unavailable")?;
        has_cursor = GetCursorPos(&mut cursor).is_ok();
    }
    let mut apps = HashMap::new();
    let mut rows = Vec::new();
    for h in handles()? {
        let id = pid(h);
        if !external(h, own) {
            continue;
        }
        let Ok(frame) = bounds(h) else { continue };
        let mut cloaked = 0u32;
        unsafe {
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        }
        if cloaked != 0 {
            continue;
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = apps.entry(id) {
            let Ok(proc) = Process::open(id, false) else {
                continue;
            };
            let mut app = proc.app(pid(front));
            if let (Some(own), Some(target)) = (own_integrity, integrity_rid(proc.handle)) {
                app["higher_integrity"] = json!(target > own);
                app["admin_target"] = json!((0x3000..0x4000).contains(&target));
            }
            entry.insert(app);
        }
        if pid(h) != id || !external(h, own) {
            continue;
        }
        let mut buf = [0u16; 1024];
        let len = unsafe { GetWindowTextW(h, &mut buf) }.max(0) as usize;
        let mini = unsafe { IsIconic(h).as_bool() };
        let mut class = [0u16; 256];
        let n = unsafe { GetClassNameW(h, &mut class) }.max(0) as usize;
        rows.push(json!({"id":h.0 as i64,"pid":id,"class":String::from_utf16_lossy(&class[..n]),"title":String::from_utf16_lossy(&buf[..len]),"bounds":frame,"onScreen":!mini,"minimized":mini,"foreground":h==front,"owner_id":unsafe { GetWindow(h,GW_OWNER) }.ok().map(|v|v.0 as i64)}));
    }
    Ok(
        json!({"screens":screens,"apps":apps.into_values().collect::<Vec<_>>(),"windows":rows,"desktop_ready":has_cursor && super::desktop::ready(),"cursor":if has_cursor {json!({"x":cursor.x,"y":cursor.y})}else{Value::Null}}),
    )
}
