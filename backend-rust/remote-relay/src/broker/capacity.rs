use crate::{Error, Result, internal};
use axum::http::StatusCode;
use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};
use tokio::sync::Semaphore;

struct Limits {
    all: Semaphore,
    asset_transfers: Semaphore,
    outstanding_assets: Semaphore,
}

impl Limits {
    fn new(all: usize, transfers: usize, outstanding: usize) -> Self {
        Self {
            all: Semaphore::new(all),
            asset_transfers: Semaphore::new(transfers),
            outstanding_assets: Semaphore::new(outstanding),
        }
    }
}

pub(super) struct Capacity {
    total: Limits,
    devices: Mutex<HashMap<String, Weak<Limits>>>,
}

impl Default for Capacity {
    fn default() -> Self {
        Self {
            total: Limits::new(64, 32, 512),
            devices: Mutex::new(HashMap::new()),
        }
    }
}

impl Capacity {
    fn device(&self, id: &str) -> Result<Arc<Limits>> {
        let mut devices = self.devices.lock().map_err(|_| internal())?;
        if let Some(limits) = devices.get(id).and_then(Weak::upgrade) {
            return Ok(limits);
        }
        devices.retain(|_, limits| limits.strong_count() != 0);
        // A Host serves six requests concurrently. Keep two available for navigation and APIs.
        let limits = Arc::new(Limits::new(20, 4, 128));
        devices.insert(id.to_owned(), Arc::downgrade(&limits));
        Ok(limits)
    }

    pub(super) async fn run<T>(
        &self,
        device: &str,
        asset: bool,
        dispatch: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let device = self.device(device)?;
        let busy = |_| Error(StatusCode::TOO_MANY_REQUESTS, "Host is busy");
        if !asset {
            let _local = device.all.try_acquire().map_err(busy)?;
            let _global = self.total.all.try_acquire().map_err(busy)?;
            return dispatch.await;
        }

        // HTTP/2 can submit a complete module graph at once. Only bodyless static reads
        // wait here. FIFO permits are released on cancellation before or after dispatch.
        let _local_backlog = device.outstanding_assets.try_acquire().map_err(busy)?;
        let _global_backlog = self.total.outstanding_assets.try_acquire().map_err(busy)?;
        tokio::time::timeout(Duration::from_secs(55), async {
            let _local_transfer = device
                .asset_transfers
                .acquire()
                .await
                .map_err(|_| internal())?;
            let _local = device.all.acquire().await.map_err(|_| internal())?;
            let _global_transfer = self
                .total
                .asset_transfers
                .acquire()
                .await
                .map_err(|_| internal())?;
            let _global = self.total.all.acquire().await.map_err(|_| internal())?;
            dispatch.await
        })
        .await
        .map_err(|_| Error(StatusCode::GATEWAY_TIMEOUT, "Host asset load timed out"))?
    }
}
