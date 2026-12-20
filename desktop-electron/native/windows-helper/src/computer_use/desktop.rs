//! Only redacted pixels leave this process. The renderer never supplies permitted handles.
use super::{inventory::*, json, unlocked, Result, Value};
use std::collections::{HashMap, HashSet};
use windows::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*},
};

pub(super) fn ready() -> bool {
    let mut cursor = POINT::default();
    unlocked() && unsafe { GetCursorPos(&mut cursor).is_ok() && GetAsyncKeyState(27) >= 0 }
}

pub(super) struct Screen<'a> {
    pub monitor: HMONITOR,
    pub rect: RECT,
    req: &'a Value,
    own: &'a HashSet<u32>,
    allowed: HashMap<i64, &'a Value>,
}

#[derive(PartialEq, Clone)]
pub(super) struct Scene {
    pub visible: Vec<Value>,
    pub masks: Vec<[i32; 4]>,
    pub focus: Option<i64>,
    pub foreground: Option<i64>,
}

impl<'a> Screen<'a> {
    pub fn new(req: &'a Value, own: &'a HashSet<u32>) -> Result<Self> {
        let monitor = HMONITOR(req["screen"].as_i64().ok_or("invalid_screen")? as _);
        let allowed = req["allowed"]
            .as_array()
            .ok_or("missing_scope")?
            .iter()
            .filter_map(|w| Some((w["id"].as_i64()?, w)))
            .collect();
        let mut screen = Self {
            monitor,
            rect: RECT::default(),
            req,
            own,
            allowed,
        };
        screen.rect = screen.geometry()?;
        Ok(screen)
    }
    fn geometry(&self) -> Result<RECT> {
        if !ready() {
            return Err("desktop_unavailable".into());
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !unsafe { GetMonitorInfoW(self.monitor, &mut info.monitorInfo) }.as_bool() {
            return Err("display_changed".into());
        }
        let name =
            String::from_utf16_lossy(info.szDevice.split(|v| *v == 0).next().unwrap_or_default());
        let r = info.monitorInfo.rcMonitor;
        if self.req["uuid"] != name
            || self.req["bounds"]
                != json!({"x":r.left,"y":r.top,"width":r.right-r.left,"height":r.bottom-r.top})
        {
            return Err("display_changed".into());
        }
        Ok(r)
    }
    pub fn scene(&self) -> Result<Scene> {
        let r = self.geometry()?;
        let mut scene = Scene {
            visible: vec![],
            masks: vec![],
            focus: None,
            foreground: None,
        };
        let front = unsafe { GetForegroundWindow() };
        let mut h = unsafe { GetTopWindow(None) }.map_err(|_| "desktop_unavailable")?;
        let mut seen = HashSet::new();
        let mut above = Vec::new();
        // Include shell surfaces skipped by EnumWindows. Unknown and protected owners stay masked.
        while !h.is_invalid() {
            let id = h.0 as i64;
            if !seen.insert(id) || seen.len() > 8192 {
                return Err("window_changed".into());
            }
            let win = h;
            h = unsafe { GetWindow(win, GW_HWNDNEXT) }.unwrap_or_default();
            if !unsafe { IsWindowVisible(win).as_bool() } || unsafe { IsIconic(win).as_bool() } {
                continue;
            }
            let mut cloaked = 0u32;
            let known = unsafe {
                DwmGetWindowAttribute(win, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4)
            }
            .is_ok();
            if known && cloaked != 0 {
                continue;
            }
            let mut b = RECT::default();
            unsafe { GetWindowRect(win, &mut b) }.map_err(|_| "window_changed")?;
            let x = b.left.max(r.left) - r.left;
            let y = b.top.max(r.top) - r.top;
            let right = b.right.min(r.right) - r.left;
            let bottom = b.bottom.min(r.bottom) - r.top;
            if x >= right || y >= bottom {
                continue;
            }
            let approved = known
                && self
                    .allowed
                    .get(&id)
                    .is_some_and(|w| verify_window(w, self.own).is_ok());
            if !approved {
                let mut pieces = vec![[
                    (x - 8).max(0),
                    (y - 8).max(0),
                    (right + 8).min(r.right - r.left),
                    (bottom + 8).min(r.bottom - r.top),
                ]];
                for area in &above {
                    pieces = pieces
                        .into_iter()
                        .flat_map(|piece| subtract(piece, *area))
                        .collect();
                    if pieces.len() > 1024 {
                        return Err("desktop_complexity".into());
                    }
                }
                scene.masks.extend(pieces);
                continue;
            }
            // Avoid masking the foreground client solely because a protected window is behind it.
            // Only subtract the interior of a regular rectangular, capturable window.
            let ex = unsafe { GetWindowLongW(win, GWL_EXSTYLE) } as u32;
            let mut affinity = 0;
            if ex & (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0 | WS_EX_NOREDIRECTIONBITMAP.0) == 0
                && unsafe { GetWindowDisplayAffinity(win, &mut affinity) }.is_ok()
                && affinity == 0
            {
                let mut area = RECT::default();
                let mut start = POINT::default();
                let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
                if !region.is_invalid() {
                    let plain = unsafe { GetWindowRgn(win, region) }.0 == 0;
                    unsafe {
                        let _ = DeleteObject(region.into());
                    }
                    if plain
                        && unsafe { GetClientRect(win, &mut area) }.is_ok()
                        && unsafe { ClientToScreen(win, &mut start) }.as_bool()
                    {
                        let l = start.x - r.left;
                        let t = start.y - r.top;
                        let clip = [
                            x.max(l + 10),
                            y.max(t + 10),
                            right.min(l + area.right - 10),
                            bottom.min(t + area.bottom - 10),
                        ];
                        if clip[2] > clip[0] && clip[3] > clip[1] {
                            above.push(clip);
                        }
                    }
                }
            }
            if win == front {
                scene.foreground = Some(id);
                let mut info = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                if unsafe { GetGUIThreadInfo(0, &mut info) }.is_ok()
                    && !info.hwndFocus.is_invalid()
                    && pid(info.hwndFocus) == pid(win)
                {
                    scene.focus = Some(info.hwndFocus.0 as i64);
                }
            }
            scene
                .visible
                .push(json!({"id":id,"rect":[x,y,right,bottom]}));
        }
        Ok(scene)
    }
}

impl Scene {
    pub fn redact(&self, pixels: &mut [u8], width: usize) {
        for &[l, t, r, b] in &self.masks {
            for row in t as usize..b as usize {
                pixels[(row * width + l as usize) * 4..(row * width + r as usize) * 4].fill(104);
            }
        }
    }
    pub fn summary(&self) -> Value {
        json!({"visible":self.visible,"masks":self.masks,"foreground":self.foreground,"focus":self.focus})
    }
}

pub(super) fn probe(req: &Value, own: &HashSet<u32>) -> Result<Value> {
    let screen = Screen::new(req, own)?;
    let scene = screen.scene()?;
    let mut points = Vec::new();
    for p in req["points"].as_array().ok_or("invalid_points")? {
        let x =
            i32::try_from(p["x"].as_i64().ok_or("invalid_point")?).map_err(|_| "invalid_point")?;
        let y =
            i32::try_from(p["y"].as_i64().ok_or("invalid_point")?).map_err(|_| "invalid_point")?;
        let r = screen.rect;
        if x < r.left
            || x >= r.right
            || y < r.top
            || y >= r.bottom
            || scene.masks.iter().any(|&[l, t, rr, b]| {
                x - r.left >= l && x - r.left < rr && y - r.top >= t && y - r.top < b
            })
        {
            return Err("protected_point".into());
        }
        let hit = unsafe { WindowFromPoint(POINT { x, y }) };
        let root = unsafe { GetAncestor(hit, GA_ROOT) };
        let id = root.0 as i64;
        let (win, proc) = verify_window(screen.allowed.get(&id).ok_or("protected_point")?, own)?;
        if win != root || pid(hit) != pid(root) {
            return Err("desktop_hit_changed".into());
        }
        points.push(json!({"x":x,"y":y,"hit":hit.0 as i64,"root":id,"pid":pid(root),"ticks":proc.instance.split(':').nth(1)}));
    }
    Ok(json!({"scene":scene.summary(),"points":points}))
}

fn subtract([x, y, r, b]: [i32; 4], [l, t, u, v]: [i32; 4]) -> Vec<[i32; 4]> {
    let (l, t, u, v) = (l.max(x), t.max(y), u.min(r), v.min(b));
    if l >= u || t >= v {
        return vec![[x, y, r, b]];
    }
    [[x, y, r, t], [x, v, r, b], [x, t, l, v], [u, t, r, v]]
        .into_iter()
        .filter(|a| a[0] < a[2] && a[1] < a[3])
        .collect()
}

#[cfg(test)]
#[path = "../../../../../test/2026-12-19_WinDesktopIntegration/mask.rs"]
mod tests;
