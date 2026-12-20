//! Session-owned loopback delivery of checked local browser subresources.
use crate::{project_git::command::path_spelling, tools::read_file::open_shared_browser_file};
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{Method, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use std::{
    io::{self, Read},
    net::TcpListener,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};
use tokio::{sync::Semaphore, task::JoinHandle};
use uuid::Uuid;

const MAX_BYTES: u64 = 100 * 1024 * 1024;

struct Assets {
    root: PathBuf,
    direct: bool,
    data: PathBuf,
    prefix: String,
    // None means paused, revoked or destroyed; reads never extend the lease.
    contact: Mutex<Option<Instant>>,
    readers: Arc<Semaphore>,
}

impl Assets {
    fn active(&self) -> bool {
        self.contact.lock().is_ok_and(|contact| {
            contact.is_some_and(|time| time.elapsed() < super::browser::CONTACT_GRACE)
        })
    }
}

pub(super) struct BrowserAssets {
    pub(super) base: String,
    state: Arc<Assets>,
    task: JoinHandle<()>,
}

impl BrowserAssets {
    pub(super) fn matches(&self, root: &Path, direct: bool) -> bool {
        self.state.root == root && self.state.direct == direct
    }

    pub(super) fn new(root: &Path, data: &Path, direct: bool) -> io::Result<Self> {
        let socket = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
        socket.set_nonblocking(true)?;
        let port = socket.local_addr()?.port();
        let listener = tokio::net::TcpListener::from_std(socket)?;
        let prefix = format!("/{}/", Uuid::new_v4().simple());
        let state = Arc::new(Assets {
            direct,
            root: root.to_owned(),
            data: data.to_owned(),
            prefix: prefix.clone(),
            contact: Mutex::new(Some(Instant::now())),
            readers: Arc::new(Semaphore::new(4)),
        });
        let router = Router::new().fallback(asset).with_state(state.clone());
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        Ok(Self {
            base: format!("http://127.0.0.1:{port}{prefix}"),
            state,
            task,
        })
    }

    pub(super) fn contact(&self, active: bool) {
        if let Ok(mut contact) = self.state.contact.lock() {
            *contact = active.then(Instant::now);
        }
    }
}

impl Drop for BrowserAssets {
    fn drop(&mut self) {
        self.contact(false);
        self.task.abort();
    }
}

async fn asset(State(state): State<Arc<Assets>>, method: Method, uri: Uri) -> Response {
    if !state.active() {
        return StatusCode::GONE.into_response();
    }
    let Some(path) = uri.path().strip_prefix(&state.prefix) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    // Keep the complete file pathname so CSS imports and module imports resolve normally.
    // URL decoding happens once, in to_file_path; the registered workspace checks every component.
    let path = path.to_owned();
    let Ok(permit) = state.readers.clone().acquire_owned().await else {
        return StatusCode::GONE.into_response();
    };
    let reader = state.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        read_asset(&reader, &path)
    })
    .await;
    if !state.active() {
        return StatusCode::GONE.into_response();
    }
    match result {
        Ok(Ok((bytes, mime))) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", mime)
            .header("Content-Length", bytes.len())
            .header("Access-Control-Allow-Origin", "null")
            .header("Cache-Control", "no-store")
            .header("Referrer-Policy", "no-referrer")
            .header("X-Content-Type-Options", "nosniff")
            .body(if method == Method::HEAD {
                Body::empty()
            } else {
                Body::from(bytes)
            })
            .unwrap(),
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

fn read_asset(state: &Assets, raw: &str) -> io::Result<(Vec<u8>, String)> {
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    if !state.active() || raw.starts_with('/') || raw.contains('\\') {
        return Err(denied());
    }
    let url = reqwest::Url::parse(&format!("file:///{raw}")).map_err(|_| denied())?;
    if url.host_str().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err(denied());
    }
    let path = url.to_file_path().map_err(|_| denied())?;
    let relative = path
        .strip_prefix(path_spelling(&state.root))
        .map_err(|_| denied())?;
    if !state.direct && let Some(guard) = crate::process_runtime::data_guard::current() {
        guard.check(&path)?;
    }
    let file = open_shared_browser_file(
        &state.root,
        &state.data,
        relative.to_str().ok_or_else(denied)?,
    )?;
    if file.metadata()?.len() > MAX_BYTES {
        return Err(denied());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(denied());
    }
    Ok((
        bytes,
        mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string(),
    ))
}

#[cfg(test)]
#[path = "../../../test/2026-12-06_RemoteFileResources/assets_tests.rs"]
mod tests;
