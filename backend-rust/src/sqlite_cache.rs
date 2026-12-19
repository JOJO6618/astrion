//! Keep one idle SQLite handle per owner and access mode. Concurrent callers
//! can open independent connections without holding a lock across SQL or I/O.
use rusqlite::Connection;
use std::{
    ops::{Deref, DerefMut},
    sync::{Arc, Mutex},
};

pub(crate) struct ConnectionCache<K>(Mutex<Option<(K, Connection)>>);

impl<K> Default for ConnectionCache<K> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<K: Eq> ConnectionCache<K> {
    pub(crate) fn checkout<E>(
        self: &Arc<Self>,
        key: K,
        open: impl FnOnce() -> Result<Connection, E>,
    ) -> Result<Lease<K>, E> {
        let idle = self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        let db = match idle {
            Some((previous, db)) if previous == key => db,
            _ => open()?,
        };
        Ok(Lease {
            cache: self.clone(),
            entry: Some((key, db)),
        })
    }
}

pub(crate) struct Lease<K> {
    cache: Arc<ConnectionCache<K>>,
    entry: Option<(K, Connection)>,
}

impl<K> Deref for Lease<K> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.entry.as_ref().expect("active SQLite lease").1
    }
}

impl<K> DerefMut for Lease<K> {
    fn deref_mut(&mut self) -> &mut Connection {
        &mut self.entry.as_mut().expect("active SQLite lease").1
    }
}

impl<K> Drop for Lease<K> {
    fn drop(&mut self) {
        // Closing a connection with an unfinished transaction rolls it back.
        if std::thread::panicking() || !self.is_autocommit() {
            return;
        }
        let mut idle = self.cache.0.lock().unwrap_or_else(|e| e.into_inner());
        if idle.is_none() {
            *idle = self.entry.take();
        }
    }
}
