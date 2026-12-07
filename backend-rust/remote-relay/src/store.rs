use crate::{Error, Result, denied, hash, internal, invalid, now, secret, unauthorized};
use axum::http::{HeaderMap, StatusCode, header::COOKIE};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

pub(crate) const SESSION_IDLE_SECONDS: i64 = 30 * 24 * 60 * 60;

#[derive(Clone)]
pub struct Registry(Arc<Mutex<Connection>>);

#[derive(Clone)]
pub(crate) struct User {
    pub id: String,
    pub name: String,
    pub admin: bool,
}

const SCHEMA: &str = "
PRAGMA foreign_keys=ON;
CREATE TABLE IF NOT EXISTS accounts(id TEXT PRIMARY KEY, name TEXT UNIQUE NOT NULL, admin INTEGER NOT NULL, password TEXT, passkey TEXT);
CREATE TABLE IF NOT EXISTS invites(code BLOB PRIMARY KEY, admin INTEGER NOT NULL, expires INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sessions(code BLOB PRIMARY KEY, owner TEXT NOT NULL REFERENCES accounts(id), expires INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS enrollments(code BLOB PRIMARY KEY, owner TEXT NOT NULL REFERENCES accounts(id), expires INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS devices(id TEXT PRIMARY KEY, owner TEXT NOT NULL REFERENCES accounts(id), name TEXT NOT NULL, kind TEXT NOT NULL, public_key BLOB UNIQUE NOT NULL, approved INTEGER NOT NULL DEFAULT 0, expires INTEGER NOT NULL, seen INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS challenges(id TEXT PRIMARY KEY, device TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE, expires INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS links(code BLOB PRIMARY KEY, device TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE, expires INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS shares(device TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE, share TEXT NOT NULL, name TEXT NOT NULL, PRIMARY KEY(device,share));
CREATE INDEX IF NOT EXISTS device_owner ON devices(owner);
";

impl Registry {
    pub fn open(dir: &Path) -> Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir).map_err(|_| internal())?;
        let directory = fs::symlink_metadata(dir).map_err(|_| internal())?;
        if !directory.is_dir() {
            return Err(invalid());
        }
        let path = dir.join("relay.sqlite3");
        match fs::symlink_metadata(&path) {
            Ok(meta) if !meta.is_file() => return Err(invalid()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(internal()),
            _ => {}
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if directory.permissions().mode() & 0o077 != 0 {
                return Err(Error(
                    StatusCode::BAD_REQUEST,
                    "Relay data directory must be private (0700)",
                ));
            }
            fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .open(&path)
                .map_err(|_| internal())?;
        }
        Self::initialize(Connection::open(path)?)
    }
    pub fn in_memory() -> Result<Self> {
        Self::initialize(Connection::open_in_memory()?)
    }
    fn initialize(db: Connection) -> Result<Self> {
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch(SCHEMA)?;
        Ok(Self(Arc::new(Mutex::new(db))))
    }
    pub(crate) fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0.lock().map_err(|_| internal())
    }
    pub fn bootstrap(&self) -> Result<String> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if tx.query_row("SELECT EXISTS(SELECT 1 FROM accounts)", [], |r| {
            r.get::<_, bool>(0)
        })? {
            return Err(denied());
        }
        let code = secret()?;
        tx.execute("DELETE FROM invites WHERE admin=1", [])?;
        tx.execute(
            "INSERT INTO invites VALUES(?,1,?)",
            params![hash(&code), now() + 900],
        )?;
        tx.commit()?;
        Ok(code)
    }
    pub(crate) fn invite(&self, user: &User) -> Result<String> {
        if !user.admin {
            return Err(denied());
        }
        let code = secret()?;
        let db = self.db()?;
        db.execute("DELETE FROM invites WHERE expires<=?", [now()])?;
        db.execute(
            "INSERT INTO invites VALUES(?,0,?)",
            params![hash(&code), now() + 86400],
        )?;
        Ok(code)
    }
    pub(crate) fn available_name(&self, name: &str, invite: &str) -> Result<()> {
        let db = self.db()?;
        let available: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM invites WHERE code=? AND expires>?) AND NOT EXISTS(SELECT 1 FROM accounts WHERE name=?)", params![hash(invite),now(),name], |r| r.get(0))?;
        if available { Ok(()) } else { Err(denied()) }
    }
    pub(crate) fn register(
        &self,
        id: &str,
        name: &str,
        invite: &str,
        password: Option<&str>,
        passkey: Option<&str>,
    ) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let admin: bool = tx
            .query_row(
                "DELETE FROM invites WHERE code=? AND expires>? RETURNING admin",
                params![hash(invite), now()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(denied)?;
        if tx.execute(
            "INSERT OR IGNORE INTO accounts VALUES(?,?,?,?,?)",
            params![id, name, admin, password, passkey],
        )? != 1
        {
            return Err(denied());
        }
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn credentials(
        &self,
        name: &str,
    ) -> Result<Option<(String, Option<String>, Option<String>)>> {
        Ok(self
            .db()?
            .query_row(
                "SELECT id,password,passkey FROM accounts WHERE name=?",
                [name],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?)
    }
    pub(crate) fn session(&self, owner: &str) -> Result<String> {
        let token = secret()?;
        let db = self.db()?;
        db.execute("DELETE FROM sessions WHERE expires<=?", [now()])?;
        db.execute(
            "INSERT INTO sessions VALUES(?,?,?)",
            params![hash(&token), owner, now() + SESSION_IDLE_SECONDS],
        )?;
        Ok(token)
    }
    pub(crate) fn user(&self, headers: &HeaderMap) -> Result<User> {
        let id = cookie(headers, "__Host-astrion_relay").ok_or_else(unauthorized)?;
        let db = self.db()?;
        let current = now();
        let user = db.query_row("SELECT a.id,a.name,a.admin FROM accounts a JOIN sessions s ON s.owner=a.id WHERE s.code=? AND s.expires>?",params![hash(id),current],|r|Ok(User{id:r.get(0)?,name:r.get(1)?,admin:r.get(2)?})).optional()?.ok_or_else(unauthorized)?;
        db.execute("UPDATE sessions SET expires=? WHERE code=? AND expires>?", params![current+SESSION_IDLE_SECONDS,hash(id),current])?;
        Ok(user)
    }
    pub(crate) fn logout(&self, headers: &HeaderMap) -> Result<()> {
        if let Some(id) = cookie(headers, "__Host-astrion_relay") {
            self.db()?
                .execute("DELETE FROM sessions WHERE code=?", [hash(id)])?;
        }
        Ok(())
    }
}

pub(crate) fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut found = None;
    for line in headers.get_all(COOKIE) {
        for item in line.to_str().ok()?.split(';') {
            if let Some((key, value)) = item.trim().split_once('=') {
                if key == name {
                    if found.is_some() || value.len() != 43 {
                        return None;
                    }
                    found = Some(value);
                }
            }
        }
    }
    found
}

#[cfg(test)]
#[path = "../../../test/2026-12-07_RemotePermissionsNavigation/relay_sessions.rs"]
mod remote_idle_tests;
