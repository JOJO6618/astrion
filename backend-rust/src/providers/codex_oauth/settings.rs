use super::{
    Bytes, Failure, Providers, Response, State, StatusCode, account_lock, json_response,
    object_body, write_private_json_blocking,
};
use crate::net::{self, ProxyConfig};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use std::{fs, io, path::Path, sync::Arc};

const FILE: &str = "codex_models.json";

fn text(value: &Value) -> Option<String> {
    if !crate::providers::truthy(value) {
        return None;
    }
    let raw = crate::responses::python_string(value);
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

pub(super) fn version(settings: &Value) -> String {
    text(&settings["client_version"]).unwrap_or_else(|| super::DEFAULT_CLIENT_VERSION.to_owned())
}

// Settings share the legacy model cache. Never replace unreadable data with defaults.
pub(super) fn read(data: &Path) -> io::Result<Value> {
    let bytes = match fs::read(data.join(FILE)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(json!({})),
        Err(e) => return Err(e),
    };
    let settings: Value = serde_json::from_slice(&bytes)?;
    if !settings.is_object() {
        return Err(io::Error::other("invalid Codex settings"));
    }
    Ok(settings)
}

fn detect() -> Option<ProxyConfig> {
    net::resolve(None).filter(|p| {
        net::manual_proxy(&p.url).is_some()
            && !p
                .no_proxy
                .as_deref()
                .is_some_and(|s| s.split([',', ';']).any(|v| v.trim() == "*"))
    })
}

// Called under the Host instance lock, before creating any runtime data or starting workers.
pub fn initialize_codex_network(data: &Path) -> io::Result<()> {
    migrate(data, detect)
}

fn migrate(data: &Path, detect: impl FnOnce() -> Option<ProxyConfig>) -> io::Result<()> {
    let mut settings = read(data)?;
    if settings["proxy_enabled"].is_boolean() {
        return Ok(());
    }
    let existing = [
        FILE,
        "host_api_token",
        "runtime/writer.lock",
        "codex_auth.json",
        "codex_accounts",
        "codex_accounts.json",
        "personalization.json",
        "providers.json",
    ]
    .iter()
    .any(|name| data.join(name).exists());
    let enabled = existing
        && (text(&settings["proxy"])
            .as_deref()
            .and_then(net::manual_proxy)
            .is_some()
            || detect().is_some());
    settings["proxy_enabled"] = json!(enabled);
    write_private_json_blocking(&data.join(FILE), &settings)
}

pub(super) fn effective_proxy(settings: &Value) -> Result<Option<ProxyConfig>, &'static str> {
    if settings["proxy_enabled"] != true {
        return Ok(None);
    }
    match text(&settings["proxy"]) {
        Some(value) => net::manual_proxy(&value).map(Some).ok_or("proxy_invalid"),
        None => Ok(detect()),
    }
}

fn payload(settings: &Value) -> Value {
    let proxy = effective_proxy(settings);
    let source = match &proxy {
        Ok(Some(p)) => p.source.label(),
        Ok(None) => "none",
        Err(_) => "invalid",
    };
    // Never put environment credentials in the UI or copy a detected URL into the saved value.
    let endpoint = proxy
        .ok()
        .flatten()
        .and_then(|p| reqwest::Url::parse(&p.url).ok())
        .map(|url| url.origin().ascii_serialization());
    json!({"success":true, "proxy_enabled":settings["proxy_enabled"] == true,
        "proxy":text(&settings["proxy"]), "proxy_source":source, "effective_proxy":endpoint,
        "client_version":version(settings)})
}

pub(super) async fn get_settings(State(app): State<Arc<Providers>>) -> Response {
    let data = app.config.data_dir.clone();
    match tokio::task::spawn_blocking(move || read(&data).map(|s| payload(&s))).await {
        Ok(Ok(body)) => json_response(StatusCode::OK, body),
        Ok(Err(error)) => Failure::internal(error.to_string()).into_response(),
        Err(error) => Failure::internal(error.to_string()).into_response(),
    }
}

pub(super) async fn save_settings(State(app): State<Arc<Providers>>, body: Bytes) -> Response {
    let patch = object_body(&body);
    if patch.get("proxy_enabled").is_some_and(|v| !v.is_boolean()) {
        return Failure::bad_request("invalid_proxy_enabled").into_response();
    }
    if let Some(value) = patch.get("proxy") {
        if !value.is_null()
            && (!value.is_string() || text(value).is_some_and(|v| net::manual_proxy(&v).is_none()))
        {
            return Failure::bad_request("proxy_invalid").into_response();
        }
    }
    let data = app.config.data_dir.clone();
    let guard = account_lock(&data, "openai-codex").lock_owned().await;
    let saved = tokio::task::spawn_blocking(move || -> io::Result<Value> {
        let _guard = guard;
        let mut settings = read(&data)?;
        let fields = settings.as_object_mut().expect("validated settings object");
        if let Some(value) = patch.get("proxy_enabled") {
            fields.insert("proxy_enabled".into(), value.clone());
        }
        for key in ["proxy", "client_version"] {
            if let Some(value) = patch.get(key) {
                if let Some(value) = text(value) {
                    fields.insert(key.into(), Value::String(value));
                } else {
                    fields.remove(key);
                }
            }
        }
        if ["proxy_enabled", "proxy", "client_version"]
            .iter()
            .any(|k| patch.get(*k).is_some())
        {
            write_private_json_blocking(&data.join(FILE), &settings)?;
        }
        Ok(payload(&settings))
    })
    .await;
    match saved {
        Ok(Ok(payload)) => json_response(StatusCode::OK, payload),
        Ok(Err(error)) => Failure::internal(error.to_string()).into_response(),
        Err(error) => Failure::internal(error.to_string()).into_response(),
    }
}

#[cfg(test)]
#[path = "../../../../test/2026-12-14_Codex代理与连接/settings.rs"]
mod tests;
