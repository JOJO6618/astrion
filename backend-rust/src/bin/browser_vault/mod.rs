use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
#[cfg(target_os = "linux")]
use std::{
    env,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    time::Instant,
};
use std::{
    fs::{self, OpenOptions},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const MAX_REQUEST: usize = 64 * 1024;
const MAX_RECORDS: usize = 1000;
const MAX_CIPHERTEXT: usize = 8 * 1024 * 1024;
const AAD: &[u8] = b"astrion-browser-vault-v1";

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Settings {
    save: bool,
    autofill: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            save: true,
            autofill: true,
        }
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Record {
    id: String,
    origin: String,
    username: String,
    password: String,
    updated_at: u64,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Data {
    records: Vec<Record>,
    settings: Settings,
    revision: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    action: String,
    origin: Option<String>,
    id: Option<String>,
    username: Option<String>,
    password: Option<String>,
    settings: Option<Settings>,
    expected_updated_at: Option<u64>,
}

fn error(code: &str, message: &str) -> Value {
    json!({"success":false,"code":code,"error":message})
}
fn metadata(r: &Record) -> Value {
    json!({"id":r.id,"origin":r.origin,"username":r.username,"updatedAt":r.updated_at})
}
fn valid_origin(s: &str) -> bool {
    if s.len() > 2048 {
        return false;
    }
    match reqwest::Url::parse(s) {
        Ok(u) => {
            (u.scheme() == "http" || u.scheme() == "https")
                && u.username().is_empty()
                && u.password().is_none()
                && u.origin().ascii_serialization() == s
        }
        Err(_) => false,
    }
}
fn bounded(s: &str, max: usize) -> bool {
    s.len() <= max && !s.contains('\0')
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

struct Vault {
    conn: Connection,
    key: aead::LessSafeKey,
    data: Data,
    #[cfg(target_os = "linux")]
    _lock: std::fs::File,
}
impl Vault {
    fn open(path: &Path, key: &[u8]) -> Result<Self, ()> {
        let key =
            aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| ())?);
        let marker_path = path.with_extension("initialized");
        let marker = match fs::symlink_metadata(&marker_path) {
            Ok(meta) => {
                if !meta.file_type().is_file() {
                    return Err(());
                }
                #[cfg(target_os = "linux")]
                if meta.nlink() != 1
                    || meta.uid() != unsafe { libc::geteuid() }
                    || meta.mode() & 0o077 != 0
                {
                    return Err(());
                }
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(()),
        };
        let database = match fs::symlink_metadata(path) {
            Ok(_) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(()),
        };
        if marker != database {
            return Err(());
        }
        if !marker {
            let mut marker_options = OpenOptions::new();
            marker_options.write(true).create_new(true);
            #[cfg(target_os = "linux")]
            marker_options
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
            let marker_file = marker_options.open(&marker_path).map_err(|_| ())?;
            marker_file.sync_all().map_err(|_| ())?;
            // Persist the directory entry before creating any database, so a crash
            // cannot turn a previously initialized vault into a fresh one.
            #[cfg(target_os = "linux")]
            std::fs::File::open(path.parent().ok_or(())?)
                .and_then(|dir| dir.sync_all())
                .map_err(|_| ())?;
        }
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(target_os = "linux")]
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
        let existed = match options.open(path) {
            Ok(_) => false,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => true,
            Err(_) => return Err(()),
        };
        let meta = fs::symlink_metadata(path).map_err(|_| ())?;
        if !meta.file_type().is_file() {
            return Err(());
        }
        #[cfg(target_os = "linux")]
        if meta.nlink() != 1 || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0
        {
            return Err(());
        }
        #[cfg(target_os = "linux")]
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(path)
            .map_err(|_| ())?;
        #[cfg(target_os = "linux")]
        if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(());
        }
        let conn = Connection::open(path).map_err(|_| ())?;
        conn.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON; PRAGMA temp_store=MEMORY;").map_err(|_| ())?;
        conn.busy_timeout(Duration::from_secs(5)).map_err(|_| ())?;
        if !existed {
            conn.execute_batch("CREATE TABLE vault (singleton INTEGER PRIMARY KEY CHECK(singleton=1), payload BLOB NOT NULL);").map_err(|_| ())?;
        }
        let mut v = Self {
            conn,
            key,
            data: Data::default(),
            #[cfg(target_os = "linux")]
            _lock: lock,
        };
        if existed {
            let length: i64 = v
                .conn
                .query_row(
                    "SELECT length(payload) FROM vault WHERE singleton=1",
                    [],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|_| ())?
                .ok_or(())?;
            if length < 28 || length as usize > MAX_CIPHERTEXT {
                return Err(());
            }
            let blob: Vec<u8> = v
                .conn
                .query_row("SELECT payload FROM vault WHERE singleton=1", [], |r| {
                    r.get(0)
                })
                .map_err(|_| ())?;
            v.data = v.decrypt(blob)?;
        } else {
            v.persist()?;
        }
        Ok(v)
    }
    fn decrypt(&self, mut blob: Vec<u8>) -> Result<Data, ()> {
        if blob.len() < 12 + aead::AES_256_GCM.tag_len() || blob.len() > MAX_CIPHERTEXT {
            return Err(());
        }
        let nonce: [u8; 12] = blob[..12].try_into().map_err(|_| ())?;
        blob.drain(..12);
        let plain = self
            .key
            .open_in_place(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(AAD),
                &mut blob,
            )
            .map_err(|_| ())?;
        let data: Data = serde_json::from_slice(plain).map_err(|_| ())?;
        if data.records.len() > MAX_RECORDS {
            return Err(());
        }
        Ok(data)
    }
    fn persist(&mut self) -> Result<(), ()> {
        let mut payload = serde_json::to_vec(&self.data).map_err(|_| ())?;
        if payload.len() > MAX_CIPHERTEXT - 28 {
            return Err(());
        }
        let mut nonce = [0u8; 12];
        SystemRandom::new().fill(&mut nonce).map_err(|_| ())?;
        self.key
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aead::Aad::from(AAD),
                &mut payload,
            )
            .map_err(|_| ())?;
        let mut blob = nonce.to_vec();
        blob.extend_from_slice(&payload);
        let tx = self.conn.transaction().map_err(|_| ())?;
        tx.execute("INSERT INTO vault (singleton,payload) VALUES (1,?1) ON CONFLICT(singleton) DO UPDATE SET payload=excluded.payload", params![blob]).map_err(|_| ())?;
        tx.commit().map_err(|_| ())
    }
    fn execute(&mut self, req: Request) -> Value {
        match req.action.as_str() {
            "list" => {
                json!({"success":true,"records":self.data.records.iter().map(metadata).collect::<Vec<_>>() })
            }
            "matches" => {
                let Some(origin) = req.origin.as_deref().filter(|s| valid_origin(s)) else {
                    return error("INVALID_REQUEST", "A canonical HTTP(S) origin is required");
                };
                json!({"success":true,"records":self.data.records.iter().filter(|r| r.origin == origin).map(metadata).collect::<Vec<_>>()})
            }
            "fill" => {
                let Some(origin) = req.origin.as_deref().filter(|s| valid_origin(s)) else {
                    return error("INVALID_REQUEST", "A canonical HTTP(S) origin is required");
                };
                let Some(id) = req.id.as_deref() else {
                    return error("INVALID_REQUEST", "An account id is required");
                };
                match self
                    .data
                    .records
                    .iter()
                    .find(|r| r.id == id && r.origin == origin)
                {
                    Some(r) => {
                        json!({"success":true,"account":{"origin":r.origin,"username":r.username,"password":r.password}})
                    }
                    None => error("NOT_FOUND", "Account not found"),
                }
            }
            "settings" => {
                if let Some(settings) = req.settings {
                    let old = self.data.settings.clone();
                    self.data.settings = settings;
                    if self.persist().is_err() {
                        self.data.settings = old;
                        return error("STORAGE_ERROR", "Vault storage failed");
                    }
                }
                json!({"success":true,"settings":self.data.settings})
            }
            "save" => {
                let Some(origin) = req.origin.filter(|s| valid_origin(s)) else {
                    return error("INVALID_REQUEST", "A canonical HTTP(S) origin is required");
                };
                let Some(username) = req.username.filter(|s| bounded(s, 4096)) else {
                    return error("INVALID_REQUEST", "A valid username is required");
                };
                let Some(password) = req.password.filter(|s| bounded(s, 16384)) else {
                    return error("INVALID_REQUEST", "A valid password is required");
                };
                if password.is_empty()
                    || self.data.records.iter().any(|r| {
                        r.origin == origin
                            && r.username == username
                            && Some(r.id.as_str()) != req.id.as_deref()
                    })
                {
                    return error("CONFLICT", "Empty password or duplicate account");
                }
                let index = match req.id.as_deref() {
                    Some(id) => match self.data.records.iter().position(|r| r.id == id) {
                        Some(i)
                            if req.expected_updated_at == Some(self.data.records[i].updated_at)
                                && self.data.records[i].origin == origin =>
                        {
                            Some(i)
                        }
                        Some(_) => return error("CONFLICT", "Account changed or origin differs"),
                        None => return error("NOT_FOUND", "Account not found"),
                    },
                    None if req.expected_updated_at.is_none()
                        && self.data.records.len() < MAX_RECORDS =>
                    {
                        None
                    }
                    None => return error("INVALID_REQUEST", "Invalid account creation"),
                };
                let Some(version) = self.data.revision.checked_add(1).map(|v| v.max(now())) else {
                    return error("STORAGE_ERROR", "Vault version exhausted");
                };
                let old_revision = self.data.revision;
                self.data.revision = version;
                let record = Record {
                    id: req.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    origin,
                    username,
                    password,
                    updated_at: version,
                };
                let old = if let Some(i) = index {
                    Some(std::mem::replace(&mut self.data.records[i], record))
                } else {
                    self.data.records.push(record);
                    None
                };
                if self.persist().is_err() {
                    self.data.revision = old_revision;
                    if let (Some(i), Some(r)) = (index, old) {
                        self.data.records[i] = r;
                    } else {
                        self.data.records.pop();
                    }
                    return error("STORAGE_ERROR", "Vault storage failed");
                }
                let r = &self.data.records[index.unwrap_or(self.data.records.len() - 1)];
                json!({"success":true,"records":[metadata(r)]})
            }
            "remove" => {
                let Some(id) = req.id else {
                    return error("INVALID_REQUEST", "An account id is required");
                };
                let Some(i) = self.data.records.iter().position(|r| r.id == id) else {
                    return error("NOT_FOUND", "Account not found");
                };
                if req.expected_updated_at != Some(self.data.records[i].updated_at) {
                    return error("CONFLICT", "Account changed");
                }
                let old = self.data.records.remove(i);
                if self.persist().is_err() {
                    self.data.records.insert(i, old);
                    return error("STORAGE_ERROR", "Vault storage failed");
                }
                json!({"success":true})
            }
            _ => error("INVALID_REQUEST", "Unknown action"),
        }
    }
}

#[cfg(target_os = "linux")]
fn handle(vault: &mut Vault, mut stream: UnixStream) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut input = Vec::new();
    let mut buf = [0u8; 4096];
    while input.len() <= MAX_REQUEST && !input.contains(&b'\n') {
        let Some(remaining) = deadline
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
        else {
            break;
        };
        if stream.set_read_timeout(Some(remaining)).is_err() {
            break;
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => input.extend_from_slice(&buf[..n]),
        }
    }
    let response = if input.len() <= MAX_REQUEST
        && input.last() == Some(&b'\n')
        && input.iter().filter(|&&b| b == b'\n').count() == 1
    {
        match serde_json::from_slice::<Request>(&input) {
            Ok(req) => vault.execute(req),
            Err(_) => error("INVALID_REQUEST", "Invalid request"),
        }
    } else {
        error("INVALID_REQUEST", "Request is incomplete or too large")
    };
    if let Ok(mut bytes) = serde_json::to_vec(&response) {
        bytes.push(b'\n');
        let _ = stream.write_all(&bytes);
    }
}

#[cfg(target_os = "linux")]
fn activation_listener() -> Result<UnixListener, ()> {
    if env::var("LISTEN_PID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        != Some(std::process::id())
        || env::var("LISTEN_FDS").ok().as_deref() != Some("1")
    {
        return Err(());
    }
    let listener = unsafe { UnixListener::from_raw_fd(3) };
    let fd = listener.as_raw_fd();
    let mut kind: libc::c_int = 0;
    let mut len = std::mem::size_of_val(&kind) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            &mut kind as *mut _ as *mut _,
            &mut len,
        )
    } != 0
        || kind != libc::SOCK_STREAM
    {
        return Err(());
    }
    let mut accepting: libc::c_int = 0;
    len = std::mem::size_of_val(&accepting) as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_ACCEPTCONN,
            &mut accepting as *mut _ as *mut _,
            &mut len,
        )
    } != 0
        || accepting != 1
        || listener.local_addr().is_err()
    {
        return Err(());
    }
    Ok(listener)
}

#[cfg(target_os = "linux")]
pub fn serve() -> Result<(), ()> {
    unsafe {
        libc::umask(0o077);
    }
    let listener = activation_listener()?;
    let credentials = env::var_os("CREDENTIALS_DIRECTORY").ok_or(())?;
    let state = env::var_os("STATE_DIRECTORY").ok_or(())?;
    // With DynamicUser, systemd can expose StateDirectory through its
    // administrator-owned /var/lib/private symlink. Check the resolved directory.
    let state = fs::canonicalize(state).map_err(|_| ())?;
    let meta = fs::symlink_metadata(&state).map_err(|_| ())?;
    if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 {
        return Err(());
    }
    let key_file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(Path::new(&credentials).join("vault-key"))
        .map_err(|_| ())?;
    if !key_file.metadata().map_err(|_| ())?.is_file() {
        return Err(());
    }
    let mut key = Vec::new();
    key_file.take(33).read_to_end(&mut key).map_err(|_| ())?;
    if key.len() != 32 {
        return Err(());
    }
    let vault = Vault::open(&state.join("vault.sqlite3"), &key);
    key.fill(0);
    let mut vault = vault?;
    for stream in listener.incoming() {
        if let Ok(stream) = stream {
            handle(&mut vault, stream);
        } else {
            return Err(());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../test/2026-12-26_LinuxVault/vault_tests.rs"]
mod tests;
