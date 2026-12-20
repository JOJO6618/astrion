// SPDX-License-Identifier: MIT
//! Verify a single Astrion-owned virtual display against WindowServer.
use super::Binding;
use crate::windows::{overlap_area, WindowBounds as Rect, WindowInfo};
use core_graphics::display::CGDisplay;
use core_graphics::event::CGEvent;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

fn valid(r: &Rect) -> bool {
    r.width > 0.0
        && r.height > 0.0
        && [r.x, r.y, r.x + r.width, r.y + r.height]
            .into_iter()
            .all(f64::is_finite)
}

fn contains(r: &Rect, w: &Rect) -> bool {
    valid(r)
        && valid(w)
        && r.x <= w.x
        && r.y <= w.y
        && w.x + w.width <= r.x + r.width
        && w.y + w.height <= r.y + r.height
}

fn isolated(
    display: &Rect,
    others: &[Rect],
    windows: &[WindowInfo],
    pid: i32,
    wid: u32,
    front: i32,
) -> bool {
    if pid == front
        || front <= 0
        || others.is_empty()
        || !valid(display)
        || others
            .iter()
            .any(|r| !valid(r) || overlap_area(r, display) > 0.0)
    {
        return false;
    }
    let mut target_seen = false;
    let mut front_seen = false;
    for w in windows.iter().filter(|w| w.is_on_screen && w.layer == 0) {
        if !valid(&w.bounds) {
            return false;
        }
        if w.window_id == wid {
            if w.pid != pid || w.z_index.is_none() || target_seen || !contains(display, &w.bounds) {
                return false;
            }
            target_seen = true;
        } else if w.pid == pid || overlap_area(display, &w.bounds) > 0.0 {
            // A sibling may be raised along with the application. A menu can
            // extend well beyond its parent, so reserve the entire display.
            return false;
        } else if w.pid == front
            && w.z_index.is_some()
            && others.iter().any(|r| contains(r, &w.bounds))
        {
            front_seen = true;
        }
    }
    target_seen && front_seen
}

fn bounds(d: CGDisplay) -> Rect {
    let r = d.bounds();
    Rect {
        x: r.origin.x,
        y: r.origin.y,
        width: r.size.width,
        height: r.size.height,
    }
}

pub(super) fn present(binding: &Binding) -> bool {
    let id = binding.display;
    let d = CGDisplay::new(id);
    if !binding.active()
        || d.is_main()
        || d.is_builtin()
        || !d.is_online()
        || !d.is_active()
        || d.is_in_mirror_set()
        || d.serial_number() != binding.serial
        || d.vendor_number() != 0x4153
        || d.model_number() != 417
    {
        return false;
    }
    crate::tools::set_window_frame::parking::uuid(id).and_then(|s| uuid::Uuid::parse_str(&s).ok())
        == Some(binding.uuid)
}

fn eligible(binding: &Binding) -> Option<bool> {
    let (pid, wid, id) = (binding.pid, binding.window, binding.display);
    let ids = CGDisplay::active_displays().ok()?;
    if !ids.contains(&id) || !present(binding) {
        return None;
    }
    let display = bounds(CGDisplay::new(id));
    let others: Vec<_> = ids
        .into_iter()
        .filter(|&i| i != id)
        .map(|i| bounds(CGDisplay::new(i)))
        .collect();
    let front = crate::apps::frontmost_pid()?;
    if std::env::var_os("CUA_DRIVER_DISABLE_KEY_FOCUS_GUARD").is_some()
        || !crate::input::skylight::key_focus_theft_available()
        || crate::input::skylight::key_focus_pid()? != front
        || crate::focus_arbiter::user_activity().button_held
    {
        return None;
    }
    let point = CGEvent::new(CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?)
        .ok()?
        .location();
    if !others.iter().any(|r| {
        point.x >= r.x && point.x < r.x + r.width && point.y >= r.y && point.y < r.y + r.height
    }) {
        return None;
    }
    let windows = crate::windows::on_screen_windows_any_layer();
    Some(
        isolated(&display, &others, &windows, pid, wid, front)
            && crate::apps::frontmost_pid() == Some(front),
    )
}

pub(super) fn allowed(binding: &Binding) -> bool {
    eligible(binding).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: f64) -> Rect {
        Rect {
            x,
            y: 0.,
            width: 1000.,
            height: 800.,
        }
    }
    fn win(pid: i32, x: f64) -> WindowInfo {
        WindowInfo {
            window_id: pid as u32,
            pid,
            app_name: String::new(),
            title: String::new(),
            bounds: Rect {
                x,
                y: 5.,
                width: 300.,
                height: 300.,
            },
            layer: 0,
            z_index: Some(pid as usize),
            is_on_screen: true,
            current_space_id: None,
            on_current_space: None,
            space_ids: None,
        }
    }
    fn ok(ws: &[WindowInfo]) -> bool {
        isolated(&rect(-1000.), &[rect(0.)], ws, 3, 3, 7)
    }
    #[test]
    fn disjoint_negative_display_despite_global_order() {
        assert!(ok(&[win(3, -800.), win(7, 1.)]));
        assert!(ok(&[win(3, -300.), win(7, 0.)]));
    }
    #[test]
    fn shared_or_spanning_windows_refuse() {
        assert!(!ok(&[win(3, -800.), win(7, -800.)]));
        assert!(!ok(&[win(3, -299.), win(7, 1.)]));
        assert!(!ok(&[win(3, -800.), win(7, -1.)]));
        assert!(!ok(&[win(3, -800.), win(7, 5.), win(9, -400.)]));
    }
    #[test]
    fn reject_unknown_or_unbound() {
        assert!(!ok(&[win(3, f64::NAN), win(7, 0.)]));
        assert!(!ok(&[win(3, -800.), win(7, f64::INFINITY)]));
        assert!(!ok(&[win(3, -800.)]));
        assert!(!ok(&[win(9, -800.), win(7, 0.)]));
        let mut t = win(3, -800.);
        t.z_index = None;
        assert!(!ok(&[t, win(7, 0.)]));
    }
    #[test]
    fn reject_sibling_and_mirror() {
        let mut sibling = win(3, 10.);
        sibling.window_id = 12;
        assert!(!ok(&[win(3, -800.), win(7, 0.), sibling]));
        assert!(!isolated(
            &rect(-1000.),
            &[rect(-1.)],
            &[win(3, -800.), win(7, 0.)],
            3,
            3,
            7
        ));
    }
}
