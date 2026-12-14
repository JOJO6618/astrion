mod core;
pub(crate) mod file_origin;
mod routes;
pub(crate) mod tools;

pub use core::*;
pub use routes::router_with_scope;

#[cfg(test)]
#[path = "../../../test/2026-11-24_Rust后端/project_git_worktree.rs"]
mod tests;
