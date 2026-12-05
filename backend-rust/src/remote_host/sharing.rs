use super::{ApiError, RemoteHost, failure, storage};
use crate::workspace_catalog::manage::RegistryError;
use astrion_remote_device::{catalog::Scope, link::AccountDirectory};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io,
};

pub(super) fn published(host: &RemoteHost) -> io::Result<Vec<Value>> {
    let catalog = host.0.registry.load()?;
    let namespace = host.store()?.share_namespace()?;
    Ok(catalog
        .workspaces
        .iter()
        .filter_map(|ws| {
            let share = catalog.remote_share(&ws.id, &namespace)?;
            // The Relay accepts printable names up to 120 UTF-8 bytes.
            let mut label = ws.label.replace(char::is_control, " ");
            label.truncate(label.floor_char_boundary(120));
            let name = if label.trim().is_empty() {
                &ws.id
            } else {
                label.trim()
            };
            Some(json!({"id":share,"name":name}))
        })
        .collect())
}

pub(super) fn read_shared(host: &RemoteHost, share: &str, args: &Value) -> Value {
    let read = || -> io::Result<Value> {
        let catalog = host.0.registry.load()?;
        let namespace = host.store()?.share_namespace()?;
        let id = uuid::Uuid::parse_str(share).map_err(io::Error::other)?;
        let ws = catalog
            .workspaces
            .iter()
            .find(|ws| catalog.remote_share(&ws.id, &namespace) == Some(id))
            .ok_or_else(|| io::Error::other("Workspace is no longer shared"))?;
        let activation = catalog.remote_activation(&ws.id, &namespace).ok_or_else(||io::Error::other("Workspace is no longer shared"))?;
        if args["operation"] != "workspace_info" && args["activation"] != activation.to_string() {
            return Err(io::Error::other("The shared workspace was closed or reopened"));
        }
        let policy = host.store()?.policy()?;
        let data = host
            .0
            .directory
            .parent()
            .ok_or_else(|| io::Error::other("Host data directory unavailable"))?;
        if matches!(args["operation"].as_str(), Some("git_summary" | "git_diff")) {
            let reader = crate::tools::read_file::ReadFile::open(&ws.path, data)?;
            let options = serde_json::from_value(args["options"].clone())?;
            let diff = args["operation"] == "git_diff";
            let result = crate::project_git::shared_git(&ws.path,reader,diff,&options);
            if host.0.registry.load()?.remote_activation(&ws.id,&namespace) != Some(activation) {return Err(io::Error::other("Sharing changed during the request"))}
            return Ok(json!({"success":true,"data":result}));
        }
        let name = args["operation"].as_str().unwrap_or_default();
        let mut result = if crate::knowledge::is_read_only_tool(name) {
            let environment: astrion_remote_device::session::Environment = serde_json::from_value(args["environment"].clone())?;
            environment.check(policy)?;
            crate::knowledge::Knowledge::open(&ws.path, data)?.execute_read_only(name,&args["arguments"]).ok_or_else(||io::Error::other("Unknown knowledge operation"))?
        } else { crate::tools::shared_read(&ws.path, data, policy, args)? };
        if host.0.registry.load()?.remote_activation(&ws.id,&namespace) != Some(activation) {return Err(io::Error::other("Sharing changed during the request"))}
        if name == "workspace_info" {result["activation"] = json!(activation);}
        Ok(result)
    };
    read().unwrap_or_else(|e| json!({"success":false,"error":e.to_string()}))
}

impl RemoteHost {
    pub(super) async fn with_directory<T>(
        &self,
        consume: impl FnOnce(&str, AccountDirectory) -> io::Result<T>,
    ) -> io::Result<T> {
        let link = self
            .0
            .online_link
            .lock()
            .map_err(|_| io::Error::other("Device link unavailable"))?
            .clone()
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotConnected, "No paired Relay connection")
            })?;
        let entries = link.account_directory().await?;
        // Forget and re-pair may occur while the Relay request is in flight. Serialize only
        // the final identity check and consumption with pairing, never the network request.
        let _guard = self.0.pairing.lock().await;
        let expected = link.identity();
        if !self.store()?.info()?.is_some_and(|device| {
            device.id == expected.id
                && device.relay == expected.relay
                && device.fingerprint == expected.fingerprint
        }) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "Device pairing changed",
            ));
        }
        consume(&expected.relay, entries)
    }

    pub(crate) async fn list_for_main_agent(
        &self,
        workspace: &str,
        root: &std::path::Path,
        conversation: &str,
    ) -> io::Result<Value> {
        self.with_directory(|relay, entries| {
            let peers = entries.devices.ok_or_else(|| {
                io::Error::new(io::ErrorKind::Unsupported, "当前 Relay 仅支持共享工作区目录，请更新 Relay 以列出同账号的所有设备。")
            })?;
            let source = self
                .0
                .registry
                .remote_source_id(workspace, root)
                .map_err(io::Error::other)?;
            let scope = Scope {
                source,
                conversation: conversation.into(),
                actor: "main".into(),
            };
            let online: HashSet<_> = peers.iter()
                .filter(|peer| peer.online)
                .map(|peer| peer.device.as_str())
                .collect();
            let available = entries.workspaces.into_iter()
                .filter(|ws| online.contains(ws.device.as_str()))
                .collect();
            let offers = self.0.catalog.lock()
                .map_err(|_| io::Error::other("Catalog unavailable"))?
                .list(&self.store()?, &scope, relay, available)?;
            let mut by_device: HashMap<String, Vec<Value>> = HashMap::new();
            for offer in offers {
                by_device.entry(offer.workspace.device).or_default().push(json!({
                    "name":offer.workspace.name,"target":offer.target,"remembered":offer.remembered}));
            }
            let devices: Vec<_> = peers.into_iter().map(|peer| {
                let workspaces = by_device.remove(&peer.device).unwrap_or_default();
                json!({"device":peer.device,"device_name":peer.device_name,"online":peer.online,"workspaces":workspaces})
            }).collect();
            Ok(json!({"success":true,"devices":devices}))
        })
        .await
    }
}

pub(super) async fn directory(State(host): State<RemoteHost>) -> Result<Json<Value>, ApiError> {
    host.with_directory(|_, entries| {
        let mut response = serde_json::to_value(entries)?;
        response["success"] = json!(true);
        Ok(Json(response))
    })
    .await
    .map_err(|error| {
        if error.kind() == io::ErrorKind::NotConnected {
            failure(StatusCode::CONFLICT, error)
        } else {
            storage(error)
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PeerWorkspace {
    device: String,
    share: String,
}

pub(super) async fn verify(
    State(host): State<RemoteHost>,
    Json(peer): Json<PeerWorkspace>,
) -> Result<Json<Value>, ApiError> {
    let link = host
        .0
        .online_link
        .lock()
        .map_err(|_| storage(io::Error::other("Device link unavailable")))?
        .clone()
        .ok_or_else(|| failure(StatusCode::CONFLICT, "Device not paired"))?;
    let workspace = link
        .directory()
        .await
        .map_err(storage)?
        .into_iter()
        .find(|ws| ws.device == peer.device && ws.share == peer.share)
        .ok_or_else(|| failure(StatusCode::NOT_FOUND, "Shared workspace unavailable"))?;
    link.verify_workspace(&workspace).await.map_err(storage)?;
    let _guard = host.0.pairing.lock().await;
    let info = host.store().map_err(storage)?.info().map_err(storage)?;
    if !info.is_some_and(|d| {
        d.id == link.identity().id
            && d.relay == link.identity().relay
            && d.fingerprint == link.identity().fingerprint
    }) {
        return Err(failure(StatusCode::CONFLICT, "Device pairing changed"));
    }
    Ok(Json(
        json!({"success":true,"verified":true,"device":workspace.device,"share":workspace.share}),
    ))
}

pub(super) async fn status(
    State(host): State<RemoteHost>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let catalog = host.0.registry.load().map_err(storage)?;
    let ws = catalog
        .by_id(&id)
        .ok_or_else(|| failure(StatusCode::NOT_FOUND, "Workspace does not exist"))?;
    let namespace = host
        .store()
        .map_err(storage)?
        .share_namespace()
        .map_err(storage)?;
    Ok(Json(
        json!({"success":true,"enabled":catalog.remote_share(&id, &namespace).is_some(),"path":ws.path}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Setting {
    enabled: bool,
    path: std::path::PathBuf,
}

pub(super) async fn set(
    State(host): State<RemoteHost>,
    Path(id): Path<String>,
    Json(setting): Json<Setting>,
) -> Result<Json<Value>, ApiError> {
    let _guard = host.0.pairing.lock().await;
    let namespace = host
        .store()
        .map_err(storage)?
        .share_namespace()
        .map_err(storage)?;
    let changed = host
        .0
        .registry
        .set_remote_shared(&id, &setting.path, &namespace, setting.enabled)
        .map_err(|err| match err {
            RegistryError::Missing => failure(StatusCode::NOT_FOUND, err),
            RegistryError::Invalid(_) => failure(StatusCode::CONFLICT, err),
            RegistryError::Storage(e) => storage(e),
        })?;
    host.0.shares_changed.notify_one();
    Ok(Json(
        json!({"success":true,"enabled":changed.details["enabled"]}),
    ))
}

pub(super) async fn revoke_grant(
    State(host): State<RemoteHost>,
    Extension(runtime): Extension<crate::runtime::Runtime>,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let store = host.store().map_err(storage)?;
    host.0
        .catalog
        .lock()
        .map_err(|_| storage(io::Error::other("Catalog unavailable")))?
        .revoke_grant(&store, &id)
        .map_err(storage)?;
    runtime.publish_pending_remote_notices()
        .map_err(|e| failure(StatusCode::SERVICE_UNAVAILABLE, e.message))?;
    host.snapshot().map_err(storage)
}
