//! Shared by independently opened registries, including the legacy importer.
//! Only the lookup is global. Never wait for a business lock under the index.
use std::{
    collections::HashMap,
    io,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, Weak},
};

use super::{normalize_conversation, registry::Registry};

#[derive(Eq, Hash, PartialEq)]
pub(super) enum Scope {
    Schema,
    Parent(String),
    Remote(String),
    Worktrees,
}

type Index = HashMap<(PathBuf, Scope), Weak<Mutex<()>>>;
static LOCKS: LazyLock<Mutex<Index>> = LazyLock::new(Mutex::default);

impl Registry {
    pub(super) fn parent_lock(&self, id: &str) -> io::Result<Arc<Mutex<()>>> {
        let parent = normalize_conversation(id).ok_or(io::ErrorKind::InvalidInput)?;
        self.scope_lock(Scope::Parent(parent))
    }

    pub(super) fn scope_lock(&self, scope: Scope) -> io::Result<Arc<Mutex<()>>> {
        // The file might not exist yet. Readers and the first writer must use
        // the same identity before and after SQLite creates it.
        let key = (self.data_dir().canonicalize()?, scope);
        let mut index = LOCKS.lock().map_err(|_| unavailable())?;
        if let Some(lock) = index.get(&key).and_then(Weak::upgrade) {
            return Ok(lock);
        }
        index.retain(|_, lock| lock.strong_count() != 0);
        let lock = Arc::new(Mutex::new(()));
        index.insert(key, Arc::downgrade(&lock));
        Ok(lock)
    }
}

pub(super) fn unavailable() -> io::Error {
    io::Error::other("Child registry is unavailable")
}
