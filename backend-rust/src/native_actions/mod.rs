//! Authenticated Host browser routes and shared native file saving.

mod platform;
mod routes;
mod save;
mod scope;

pub use routes::NativeActions;
pub use save::{SaveError, save_file, save_file_from};

#[cfg(test)]
#[path = "../../../test/2026-11-26_Rust宿主交互/native_actions.rs"]
mod tests;

/// The caller has already resolved the user's persisted attachment and validated its file capability.
pub(crate) fn open_verified_path(path: &std::path::Path) -> std::io::Result<()> {
    use platform::Platform;
    platform::System.open_path(path)
}
