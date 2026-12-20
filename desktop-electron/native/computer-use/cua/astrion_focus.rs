// SPDX-License-Identifier: MIT
//! Private stdio metadata from the owning Astrion controller. It never enters
//! a tool schema or changes the driver's delivery mode or authorization.
use serde_json::Value;
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    Arc,
};
use uuid::Uuid;

pub const KEY: &str = "astrion/menu-focus-v1";

tokio::task_local! {
    pub(crate) static CURRENT: Option<Binding>;
}

#[derive(Debug, Clone)]
pub struct Binding {
    pub pid: i32,
    pub window: u32,
    pub display: u32,
    pub serial: u32,
    pub uuid: Uuid,
    active: Arc<AtomicBool>,
    progress: Arc<AtomicU8>,
}

pub(crate) struct RequestScope(pub Option<Binding>);

impl Drop for RequestScope {
    fn drop(&mut self) {
        if let Some(b) = &self.0 {
            b.active.store(false, Ordering::Release);
        }
    }
}

impl Binding {
    pub(crate) fn parse(name: &str, args: &Value, params: &Value) -> Option<Self> {
        if !matches!(
            name,
            "click" | "press_key" | "hotkey" | "set_value" | "invoke_menu"
        ) {
            return None;
        }
        if !(args["delivery_mode"] == "background"
            || (name == "set_value" && args.get("delivery_mode").is_none()))
        {
            return None;
        }
        let meta = params.get("_meta")?.get(KEY)?;
        let session = args.get("session")?.as_str()?;
        if !session.starts_with("astrion-")
            || meta["session"] != session
            || meta["pid"] != args["pid"]
            || meta["window"] != args["window_id"]
        {
            return None;
        }
        let id = |key: &str| {
            u32::try_from(meta.get(key)?.as_u64()?)
                .ok()
                .filter(|n| *n != 0)
        };
        let uuid = Uuid::parse_str(meta.get("uuid")?.as_str()?).ok()?;
        if uuid.is_nil() {
            return None;
        }
        Some(Self {
            pid: i32::try_from(id("pid")?).ok()?,
            window: id("window")?,
            display: id("display")?,
            serial: id("serial")?,
            uuid,
            active: Arc::new(AtomicBool::new(true)),
            progress: Arc::new(AtomicU8::new(0)),
        })
    }

    // Capture before entering spawn_blocking. Each call owns its own lifetime.
    pub fn current(pid: i32) -> Option<Self> {
        CURRENT
            .try_with(Clone::clone)
            .ok()
            .flatten()
            .filter(|b| b.pid == pid && b.active())
    }

    pub fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn armed(&self) {
        self.progress.fetch_max(1, Ordering::Release);
    }
    pub fn released(&self) {
        self.progress.store(2, Ordering::Release);
    }
    pub fn awaiting_release(&self) -> bool {
        self.active() && self.progress.load(Ordering::Acquire) == 1
    }
    pub(crate) fn status(&self) -> &'static str {
        match self.progress.load(Ordering::Acquire) {
            2 => "released",
            1 => "armed",
            _ => "standard",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request() -> (Value, Value) {
        let args =
            json!({"session":"astrion-a", "pid":7, "window_id":9, "delivery_mode":"background"});
        let meta = json!({"_meta":{(KEY):{"session":"astrion-a", "pid":7, "window":9, "display":2,
            "uuid":"aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa", "serial":73}}});
        (args, meta)
    }

    #[test]
    fn metadata_is_scoped_to_the_exact_background_call() {
        let (mut args, meta) = request();
        assert!(Binding::parse("click", &args, &meta).is_some());
        assert!(Binding::parse("get_window_state", &args, &meta).is_none());
        assert!(Binding::parse("click", &args, &Value::Null).is_none());
        for field in ["window", "pid", "session", "uuid", "serial", "display"] {
            let mut mismatch = meta.clone();
            mismatch["_meta"][KEY][field] = json!(0);
            assert!(Binding::parse("click", &args, &mismatch).is_none());
        }
        args["delivery_mode"] = json!("foreground");
        assert!(Binding::parse("click", &args, &meta).is_none());
    }

    #[test]
    fn handing_a_marker_to_the_worker_does_not_finish_a_press() {
        let (args, meta) = request();
        let binding = Binding::parse("click", &args, &meta).unwrap();
        assert!(!binding.awaiting_release());
        binding.armed();
        let worker = binding.clone();
        assert!(binding.awaiting_release());
        worker.released();
        binding.armed();
        assert!(!binding.awaiting_release());
        assert_eq!(binding.status(), "released");
    }

    #[tokio::test]
    async fn completion_invalidates_blocking_work_and_leaves_no_tail() {
        let (args, meta) = request();
        let owner = RequestScope(Binding::parse("click", &args, &meta));
        let captured = CURRENT
            .scope(owner.0.clone(), async {
                assert!(Binding::current(8).is_none());
                Binding::current(7).unwrap()
            })
            .await;
        assert!(Binding::current(7).is_none());
        assert!(captured.active());
        captured.armed();
        drop(owner);
        assert!(!captured.active());
        assert!(!captured.awaiting_release());
    }
}
