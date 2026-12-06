//! Human-operated browser access to this Host from its enrolled Relay.
mod sharing;
mod connection;
mod environment;
mod browser;
mod browser_assets;

use crate::{
    net,
    web_auth::{WebAuth, remote::RemoteBrowsers},
    workspace_catalog::manage::WorkspaceRegistry,
};
use astrion_remote_device::{
    ExecutionPolicy, MANIFEST_PATH,
    browser::BrowserReply,
    identity::{DeviceInfo, DeviceStore},
    link::{DeviceLink, enroll},
    manifest, transport,
};
use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    routing::{get, patch, post},
};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    future::pending,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    task::{JoinHandle, JoinSet},
};

#[derive(Clone)]
pub struct RemoteHost(Arc<HostState>);
struct HostState {
    directory: PathBuf,
    registry: WorkspaceRegistry,
    browser: browser::BrowserSessions,
    processes: crate::tools::shared_process::ProcessSessions,
    pending_process_notices: Mutex<std::collections::HashSet<String>>,
    shares_changed: tokio::sync::Notify,
    online_link: Mutex<Option<DeviceLink>>,
    catalog: Mutex<astrion_remote_device::catalog::Catalog>,
    store: Mutex<Option<DeviceStore>>,
    last_seen: Mutex<Option<(String, Instant)>>,
    pairing: AsyncMutex<()>,
    changed: watch::Sender<()>,
}

impl RemoteHost {
    pub fn new(data: &Path, registry: WorkspaceRegistry) -> Self {
        Self(Arc::new(HostState {
            directory: data.join("remote-device"),
            registry,
            browser: Default::default(),
            processes: Default::default(),
            pending_process_notices: Default::default(),
            shares_changed: Default::default(),
            online_link: Default::default(),
            catalog: Default::default(),
            store: Default::default(),
            last_seen: Default::default(),
            pairing: Default::default(),
            changed: watch::channel(()).0,
        }))
    }

    pub(crate) fn configure_target_processes(&self, deploy: &Path, data: &Path) -> io::Result<()> {
        self.0.processes.configure(deploy, data)
    }

    pub(crate) fn mark_process_notices(&self, binding: &str, pending: bool) {
        if let Ok(mut state) = self.0.pending_process_notices.lock() {
            if pending { state.insert(binding.to_owned()); } else { state.remove(binding); }
        }
    }

    pub(crate) fn process_notices_pending(&self, binding: &str) -> bool {
        self.0.pending_process_notices.lock().is_ok_and(|state| state.contains(binding))
    }

    fn reap_processes(&self) {
        let Ok(catalog) = self.0.registry.load() else { return; };
        let Ok(namespace) = self.store().and_then(|store| store.share_namespace()) else { return; };
        self.0.processes.reap(|workspace, _, activation, _| catalog.remote_activation(workspace, &namespace) != Some(activation));
    }

    fn store(&self) -> io::Result<DeviceStore> {
        let mut slot = self
            .0
            .store
            .lock()
            .map_err(|_| io::Error::other("Device store unavailable"))?;
        if let Some(store) = slot.as_ref() {
            return Ok(store.clone());
        }
        let store = DeviceStore::open(&self.0.directory)?;
        *slot = Some(store.clone());
        Ok(store)
    }

    fn snapshot(&self) -> io::Result<Json<Value>> {
        let store = self.store()?;
        let device = store.info()?;
        let saved = store.grants()?;
        // Names are presentation data. Missing registrations must still be revocable by grant ID.
        let catalog = if saved.is_empty() { None } else { self.0.registry.load().ok() };
        let grants: Vec<_> = saved.into_iter().map(|grant| {
            let name = catalog.as_ref().and_then(|catalog| catalog.remote_source_label(&grant.source));
            json!({"id":grant.id, "source":grant.source, "source_name":name,
                "device_name":grant.device_name, "workspace_name":grant.workspace_name})
        }).collect();
        let last = self
            .0
            .last_seen
            .lock()
            .map_err(|_| io::Error::other("Device status unavailable"))?;
        let online = device
            .as_ref()
            .zip(last.as_ref())
            .is_some_and(|(d, (id, time))| d.id == *id && time.elapsed() < Duration::from_secs(45));
        Ok(Json(
            json!({"success":true, "device":device, "online":online, "policy":store.policy()?,"grants":grants}),
        ))
    }

    pub fn routes(&self, auth: &WebAuth, runtime: crate::runtime::Runtime) -> Router {
        let settings = Router::new()
            .route("/api/remote/device", get(status))
            .route("/api/remote/workspaces/{workspace}/conversations/{conversation}/disconnect", post(environment::disconnect))
            .route("/api/remote/workspaces/{workspace}/conversations/{conversation}/environment", get(environment::get).patch(environment::update))
            .route("/api/remote/workspaces", get(sharing::directory))
            .route("/api/remote/workspaces/verify", post(sharing::verify))
            .route(
                "/api/remote/workspaces/{id}/sharing",
                get(sharing::status).put(sharing::set),
            )
            .route("/api/remote/device/pair", post(pair))
            .route("/api/remote/device/forget", post(forget))
            .route("/api/remote/device/policy", patch(set_policy))
            .route("/api/remote/device/grants/{id}", axum::routing::delete(sharing::revoke_grant))
            .layer(axum::Extension(runtime))
            .with_state(self.clone());
        Router::new()
            .route(MANIFEST_PATH, get(|| async { Json(manifest("host")) }))
            .merge(auth.protect_api(settings))
    }

    pub fn start(&self, auth: WebAuth, router: Router, runtime: crate::runtime::Runtime) -> JoinHandle<()> {
        let host = self.clone();
        let mut changed = self.0.changed.subscribe();
        tokio::spawn(async move {
            // Recover a committed revocation even if the owner never starts another model turn.
            if let Err(error) = runtime.publish_pending_remote_notices() {
                eprintln!("Remote workspace notification recovery: {error}");
            }
            loop {
                changed.borrow_and_update();
                if let Ok(mut link) = host.0.online_link.lock() {
                    *link = None;
                }
                let run = async {
                    // A Host that was never paired performs no network or device store writes at startup.
                    if !host.0.directory.join("device.sqlite3").try_exists()? {
                        return pending().await;
                    }
                    let store = host.store()?;
                    let Some(info) = store.info()?.filter(|d| d.role == "host") else {
                        return pending().await;
                    };
                    let link = DeviceLink::new(relay_client()?, store)?;
                    *host
                        .0
                        .online_link
                        .lock()
                        .map_err(|_| io::Error::other("Device link unavailable"))? =
                        Some(link.clone());
                    let browsers = RemoteBrowsers::new(auth.clone(), router.clone());
                    tokio::join!(
                        host.heartbeat(&info, &link, &runtime),
                        browser_requests(&link, &browsers),
                        host.renew_browser_bindings(&link, &runtime),
                    );
                    Ok::<(), io::Error>(())
                };
                tokio::select! {
                    biased;
                    _ = changed.changed() => continue,
                    _ = run => {},
                }
                tokio::select! {
                    _ = changed.changed() => {},
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {},
                }
            }
        })
    }

    async fn heartbeat(&self, info: &DeviceInfo, link: &DeviceLink,
        runtime: &crate::runtime::Runtime,
    ) {
        let mut ticks = tokio::time::interval(Duration::from_secs(12));
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = ticks.tick() => {},
                _ = self.0.shares_changed.notified() => {},
                _ = tokio::time::sleep(Duration::from_secs(3)), if self.0.browser.active() || self.0.processes.active() => {},
            }
            self.0.browser.cleanup(self, runtime);
            self.reap_processes();
            let success = match sharing::published(self) {
                Ok(shares) => link.publish_shares(&shares, |share,args| sharing::read_shared(self,share,args,runtime), |id| {
                    Ok(sharing::published(self)?.iter().any(|row| row["id"] == id))
                }).await.is_ok(),
                Err(_) => false,
            };
            if let Ok(mut last) = self.0.last_seen.lock() {
                *last = success.then(|| (info.id.clone(), Instant::now()));
            }
        }
    }
}

async fn browser_requests(link: &DeviceLink, browsers: &RemoteBrowsers) {
    let mut requests = JoinSet::new();
    let mut retry = Duration::from_secs(1);
    loop {
        while requests.try_join_next().is_some() {}
        if requests.len() >= 6 {
            requests.join_next().await;
        }
        let job = match link.next_web_request().await {
            Ok(job) => {
                retry = Duration::from_secs(1);
                job
            }
            Err(_) => {
                tokio::time::sleep(retry).await;
                retry = (retry * 2).min(Duration::from_secs(15));
                continue;
            }
        };
        if let Some(job) = job {
            let link = link.clone();
            let browsers = browsers.clone();
            requests.spawn(async move {
                let id = job.id.clone();
                let reply = match browsers.serve(job).await {
                    Ok(reply) => reply,
                    Err(_) => BrowserReply {
                        id,
                        status: 502,
                        headers: vec![],
                        body: String::new(),
                    },
                };
                // An abandoned web request is never executed again or used to cancel a Host task.
                let _ = link.reply_to_browser(&reply).await;
            });
        }
    }
}

fn relay_client() -> io::Result<Client> {
    transport::client(net::apply(Client::builder(), net::resolve(None).as_ref()))
}

type ApiError = (StatusCode, Json<Value>);
fn failure(status: StatusCode, message: impl ToString) -> ApiError {
    (
        status,
        Json(json!({"success":false,"error":message.to_string()})),
    )
}
fn storage(err: io::Error) -> ApiError {
    failure(StatusCode::SERVICE_UNAVAILABLE, err)
}
async fn status(State(host): State<RemoteHost>) -> Result<Json<Value>, ApiError> {
    host.snapshot().map_err(storage)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    relay: String,
    code: String,
    name: String,
}
async fn pair(
    State(host): State<RemoteHost>,
    Json(form): Json<Pair>,
) -> Result<Json<Value>, ApiError> {
    let _guard = host.0.pairing.lock().await;
    let name = form.name.trim();
    if name.is_empty()
        || name.len() > 120
        || name.chars().any(char::is_control)
        || form.code.trim().len() != 43
    {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            "Invalid device name or pairing code",
        ));
    }
    let store = host.store().map_err(storage)?;
    if store.info().map_err(storage)?.is_some() {
        return Err(failure(StatusCode::CONFLICT, "Device is already paired"));
    }
    let client = relay_client().map_err(storage)?;
    enroll(&client, &store, &form.relay, name, "host", form.code.trim())
        .await
        .map_err(|e| failure(StatusCode::BAD_REQUEST, e))?;
    host.0.changed.send_replace(());
    host.snapshot().map_err(storage)
}

#[derive(Deserialize)]
struct DeviceId {
    id: String,
}
fn check_device(store: &DeviceStore, id: &str) -> Result<(), ApiError> {
    if store.info().map_err(storage)?.is_some_and(|d| d.id == id) {
        return Ok(());
    }
    Err(failure(StatusCode::CONFLICT, "The paired device changed"))
}
async fn forget(
    State(host): State<RemoteHost>,
    axum::Extension(runtime): axum::Extension<crate::runtime::Runtime>,
    Json(form): Json<DeviceId>,
) -> Result<Json<Value>, ApiError> {
    let _guard = host.0.pairing.lock().await;
    let store = host.store().map_err(storage)?;
    check_device(&store, &form.id)?;
    store.forget().map_err(storage)?;
    host.0.browser.release_all(&runtime);
    host.0.processes.reap(|_, _, _, _| true);
    *host.0.catalog.lock().map_err(|_| storage(io::Error::other("Catalog unavailable")))? = Default::default();
    host.0.changed.send_replace(());
    host.snapshot().map_err(storage)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyUpdate {
    id: String,
    allow_direct: Option<bool>,
    allow_single_full_access: Option<bool>,
}
async fn set_policy(
    State(host): State<RemoteHost>,
    Json(form): Json<PolicyUpdate>,
) -> Result<Json<Value>, ApiError> {
    let _guard = host.0.pairing.lock().await;
    let store = host.store().map_err(storage)?;
    check_device(&store, &form.id)?;
    let old = store.policy().map_err(storage)?;
    store
        .set_policy(ExecutionPolicy {
            allow_direct: form.allow_direct.unwrap_or(old.allow_direct),
            allow_single_full_access: form
                .allow_single_full_access
                .unwrap_or(old.allow_single_full_access),
        })
        .map_err(storage)?;
    host.snapshot().map_err(storage)
}
