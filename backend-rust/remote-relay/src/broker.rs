mod capacity;

use crate::{Error, Result, denied, internal, invalid, secret};
use astrion_remote_device::browser::{BrowserReply, BrowserRequest};
use axum::http::StatusCode;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{Notify, oneshot};

struct Entry {
    id: String,
    device: String,
    session: String,
    request: Option<BrowserRequest>,
    done: oneshot::Sender<BrowserReply>,
}
#[derive(Default)]
pub(crate) struct Broker {
    queue: Mutex<VecDeque<Entry>>,
    wake: Notify,
    capacity: capacity::Capacity,
}
struct Waiting {
    broker: Arc<Broker>,
    id: String,
}
impl Drop for Waiting {
    fn drop(&mut self) {
        if let Ok(mut q) = self.broker.queue.lock() {
            q.retain(|e| e.id != self.id);
        }
    }
}
impl Broker {
    pub async fn send(self: &Arc<Self>, device: &str, req: BrowserRequest) -> Result<BrowserReply> {
        let asset = matches!(req.method.as_str(), "GET" | "HEAD")
            && req.body.is_empty()
            && req.path.starts_with("/static/");
        self.capacity
            .run(device, asset, self.dispatch(device, req))
            .await
    }

    async fn dispatch(
        self: &Arc<Self>,
        device: &str,
        mut req: BrowserRequest,
    ) -> Result<BrowserReply> {
        let id = secret()?;
        req.id = id.clone();
        let (done, wait) = oneshot::channel();
        {
            let mut q = self.queue.lock().map_err(|_| internal())?;
            let bytes: usize = q
                .iter()
                .filter_map(|e| e.request.as_ref())
                .map(|r| r.body.len())
                .sum();
            if bytes + req.body.len() > 48 * 1024 * 1024 {
                return Err(Error(StatusCode::TOO_MANY_REQUESTS, "Relay is busy"));
            }
            q.push_back(Entry {
                id: id.clone(),
                device: device.to_owned(),
                session: req.session.clone(),
                request: Some(req),
                done,
            });
        }
        let _waiting = Waiting {
            broker: self.clone(),
            id,
        };
        self.wake.notify_waiters();
        tokio::time::timeout(Duration::from_secs(35), wait)
            .await
            .map_err(|_| Error(StatusCode::GATEWAY_TIMEOUT, "Host did not reply"))?
            .map_err(|_| Error(StatusCode::SERVICE_UNAVAILABLE, "Host disconnected"))
    }
    pub async fn take(
        &self,
        device: &str,
        validate: impl Fn(&str) -> bool,
    ) -> Result<Option<BrowserRequest>> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let notified = self.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut q = self.queue.lock().map_err(|_| internal())?;
                q.retain(|e| e.device != device || validate(&e.session));
                if let Some(req) = q
                    .iter_mut()
                    .filter(|e| e.device == device)
                    .find_map(|e| e.request.take())
                {
                    return Ok(Some(req));
                }
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return Ok(None);
            }
        }
    }
    pub fn resolve(&self, device: &str, reply: BrowserReply) -> Result<()> {
        if !(200..600).contains(&reply.status) || reply.headers.len() > 64 {
            return Err(invalid());
        }
        let mut q = self.queue.lock().map_err(|_| internal())?;
        let pos = q
            .iter()
            .position(|e| e.id == reply.id && e.device == device && e.request.is_none())
            .ok_or_else(denied)?;
        let entry = q.remove(pos).ok_or_else(denied)?;
        entry.done.send(reply).map_err(|_| denied())
    }
}
