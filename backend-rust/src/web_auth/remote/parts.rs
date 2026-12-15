//! A remote tab reads one immutable response in order. Relay still carries
//! ordinary HTTP bodies and never receives the private Host cookie.
use super::*;
use axum::body::Bytes;
use flate2::{Compression, write::GzEncoder};
use std::{io::Write, time::Duration};
use uuid::Uuid;

pub(super) const PREFIX: &str = "/api/remote-response/";
pub(super) const LIMIT: usize = 256 * 1024 * 1024;
const PART: usize = 4 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(45);
const MANIFEST: &str = "application/vnd.astrion.parts+json";

struct Pending {
    session: String,
    cookie: HeaderValue,
    body: Bytes,
    offset: usize,
    touched: Instant,
    compress: bool,
}

#[derive(Clone, Default)]
pub(super) struct Parts(Arc<Mutex<HashMap<Uuid, Pending>>>);

pub(super) fn error(id: String, status: u16, code: &str, message: &str) -> BrowserReply {
    let data = serde_json::json!({"success":false,"code":code,"error":message});
    json_reply(id, status, "application/json", data)
}

fn json_reply(id: String, status: u16, mime: &str, data: serde_json::Value) -> BrowserReply {
    BrowserReply {
        id,
        status,
        headers: vec![("content-type".into(), mime.into())],
        body: URL_SAFE_NO_PAD.encode(data.to_string()),
    }
}

pub(super) async fn encode(
    id: String,
    status: u16,
    mut headers: Vec<(String, String)>,
    body: Bytes,
    compress: bool,
) -> io::Result<BrowserReply> {
    let pack = move || -> io::Result<BrowserReply> {
        let mut packed = None;
        if compress && body.len() >= 128 * 1024 {
            let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
            gzip.write_all(&body)?;
            let data = gzip.finish()?;
            if data.len() < body.len() {
                headers.push(("content-encoding".into(), "gzip".into()));
                packed = Some(data);
            }
        }
        let body = URL_SAFE_NO_PAD.encode(packed.as_deref().unwrap_or(&body));
        Ok(BrowserReply {
            id,
            status,
            headers,
            body,
        })
    };
    tokio::task::spawn_blocking(pack)
        .await
        .map_err(io::Error::other)?
}

impl Parts {
    pub(super) fn start(
        &self,
        id: String,
        session: String,
        cookie: HeaderValue,
        body: Bytes,
        mime: &str,
    ) -> io::Result<BrowserReply> {
        let key = Uuid::new_v4();
        let size = body.len();
        let mut entries = self
            .0
            .lock()
            .map_err(|_| io::Error::other("Remote buffer unavailable"))?;
        entries.retain(|_, entry| entry.touched.elapsed() < IDLE);
        let used: usize = entries.values().map(|entry| entry.body.len()).sum();
        if size > LIMIT.saturating_sub(used) {
            return Ok(error(
                id,
                503,
                "remote_buffer_busy",
                "大响应传输繁忙，请稍后重试。",
            ));
        }
        entries.insert(
            key,
            Pending {
                session,
                cookie,
                body,
                offset: 0,
                touched: Instant::now(),
                compress: mime == "application/json",
            },
        );
        drop(entries);
        let weak = Arc::downgrade(&self.0);
        tokio::spawn(async move {
            let mut wait = IDLE;
            loop {
                tokio::time::sleep(wait).await;
                let Some(cache) = weak.upgrade() else {
                    break;
                };
                let Ok(mut entries) = cache.lock() else {
                    break;
                };
                let Some(entry) = entries.get(&key) else {
                    break;
                };
                wait = IDLE.saturating_sub(entry.touched.elapsed());
                if wait.is_zero() {
                    entries.remove(&key);
                    break;
                }
            }
        });
        Ok(json_reply(
            id,
            200,
            MANIFEST,
            serde_json::json!({"key":key,"size":size,"part":PART,"mime":mime}),
        ))
    }

    fn take(&self, path: &str, session: &str, cookie: &HeaderValue) -> Option<(Bytes, bool)> {
        let (key, offset) = path.strip_prefix(PREFIX)?.split_once('/')?;
        let key = Uuid::parse_str(key).ok()?;
        let mut entries = self.0.lock().ok()?;
        let entry = entries.get_mut(&key)?;
        if entry.session != session || entry.cookie != cookie || entry.touched.elapsed() >= IDLE {
            return None;
        }
        if offset == "cancel" {
            entries.remove(&key);
            return Some((Bytes::new(), false));
        }
        if offset.parse::<usize>().ok()? != entry.offset {
            return None;
        }
        let end = (entry.offset + PART).min(entry.body.len());
        let bytes = entry.body.slice(entry.offset..end);
        let compress = entry.compress;
        entry.offset = end;
        entry.touched = Instant::now();
        if end == entry.body.len() {
            entries.remove(&key);
        }
        Some((bytes, compress))
    }

    pub(super) async fn read(
        &self,
        auth: &WebAuth,
        id: String,
        session: &str,
        req: Request<Body>,
    ) -> io::Result<BrowserReply> {
        if req.method() != Method::GET
            || !crate::web_auth::browser_session(auth, req.headers(), true)
                .await
                .authenticated
        {
            return Ok(error(
                id,
                401,
                "remote_session_expired",
                "远程会话已失效，请重新打开设备。",
            ));
        }
        let part = req
            .headers()
            .get(COOKIE)
            .and_then(|cookie| self.take(req.uri().path(), session, cookie));
        let Some((bytes, compress)) = part else {
            return Ok(error(
                id,
                410,
                "remote_part_expired",
                "远程响应已过期，请重新加载。",
            ));
        };
        encode(
            id,
            200,
            vec![("content-type".into(), "application/octet-stream".into())],
            bytes,
            compress,
        )
        .await
    }
}

#[cfg(test)]
#[path = "../../../../test/2026-12-16_RemotePayload/parts.rs"]
mod tests;
