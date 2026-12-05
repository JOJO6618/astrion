//! The standalone Runner reads with the same capability-scoped file implementation as Host.
#[allow(dead_code, unused_imports)]
#[path = "../../src/tools/read_file.rs"]
pub(crate) mod read_file;

#[path = "../../src/tools/shared_read.rs"]
mod shared_read;
pub(crate) use shared_read::shared_read;
