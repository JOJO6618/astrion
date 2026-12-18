//! Transient native press times for an opted-in direct-stdio click request.
//! This scope observes dispatch only. It neither authorizes nor waits for input.
use crate::protocol::Request;
use serde_json::json;
use std::future::Future;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

pub fn request_id(request: &Request) -> Option<u64> {
    let params = request.params.as_ref()?;
    let id = request.id.as_ref()?.as_u64()?;
    (request.method == "tools/call"
        && params.get("name")? == "click"
        && params.get("_meta")?.get("astrion/click-v1")?.as_u64()? == id)
        .then_some(id)
}

struct Presses {
    last: AtomicI64,
    tx: mpsc::Sender<(i64, u64)>,
}

tokio::task_local! {
    static CURRENT: Arc<Presses>;
}

// AX and mouse delivery run on the blocking pool. Carry only this request's
// channel across that boundary, never a process-wide current request ID.
pub fn spawn_blocking<F, R>(work: F) -> tokio::task::JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let scope = CURRENT.try_with(Arc::clone).ok();
    tokio::task::spawn_blocking(move || match scope {
        Some(scope) => CURRENT.sync_scope(scope, work),
        None => work(),
    })
}

pub fn down(tap: i64) {
    if !(1..=3).contains(&tap) {
        return;
    }
    let _ = CURRENT.try_with(|scope| {
        // AX may fall through to a mouse route for the same logical press.
        if scope
            .last
            .compare_exchange(tap - 1, tap, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            if let Ok(time) = SystemTime::now().duration_since(UNIX_EPOCH) {
                let _ = scope.tx.try_send((tap, time.as_millis() as u64));
            }
        }
    });
}

async fn notify(
    writer: &mut (impl AsyncWrite + Unpin),
    id: u64,
    (tap, started_at): (i64, u64),
) -> std::io::Result<()> {
    let event = json!({
        "jsonrpc": "2.0", "method": "notifications/astrion/click",
        "params": {"requestId": id, "tap": tap, "startedAt": started_at}
    });
    writer.write_all(format!("{event}\n").as_bytes()).await?;
    writer.flush().await
}

/// The direct transport owns the sole writer. Drain a fast final press even
/// when the tool future becomes ready in the same poll as the channel.
pub async fn forward<T>(
    id: Option<u64>,
    call: impl Future<Output = T>,
    writer: &mut (impl AsyncWrite + Unpin),
) -> std::io::Result<T> {
    let Some(id) = id else { return Ok(call.await) };
    let (tx, mut rx) = mpsc::channel(3);
    let scope = Arc::new(Presses {
        last: AtomicI64::new(0),
        tx,
    });
    let call = CURRENT.scope(scope, call);
    tokio::pin!(call);
    loop {
        tokio::select! {
            Some(press) = rx.recv() => notify(writer, id, press).await?,
            result = &mut call => {
                rx.close();
                while let Ok(press) = rx.try_recv() {
                    notify(writer, id, press).await?;
                }
                return Ok(result);
            }
        }
    }
}
