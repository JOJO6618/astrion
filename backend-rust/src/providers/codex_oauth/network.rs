//! Pool only HTTP transport. Account headers and request bodies stay per request.
use super::{CodexConfig, settings};
use crate::net::{self, ProxyConfig};
use reqwest::Client;
use serde_json::json;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::Duration,
};

#[derive(Default)]
struct Pool {
    data: PathBuf,
    enabled: bool,
    proxy: Option<ProxyConfig>,
    clients: HashMap<Duration, Client>,
}

impl Pool {
    fn checkout(
        &mut self,
        data: PathBuf,
        enabled: bool,
        proxy: Option<ProxyConfig>,
        timeout: Duration,
    ) -> Result<(Client, Trace), String> {
        if self.data != data || self.enabled != enabled || self.proxy != proxy {
            self.clients.clear();
            self.data = data;
            self.enabled = enabled;
            self.proxy = proxy;
        }
        let trace = Trace {
            source: self
                .proxy
                .as_ref()
                .map_or(if enabled { "undetected" } else { "off" }, |p| {
                    p.source.label()
                }),
            client_cached: self.clients.contains_key(&timeout),
        };
        if let Some(client) = self.clients.get(&timeout) {
            return Ok((client.clone(), trace));
        }
        // Explicitly disable reqwest's own discovery, including when the switch is off.
        // The 5s quota client must never shorten the 10s Responses connect deadline.
        let builder = Client::builder()
            .no_proxy()
            .connect_timeout(timeout)
            .redirect(reqwest::redirect::Policy::none())
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(4);
        let client = net::apply(builder, self.proxy.as_ref())
            .build()
            .map_err(|error| format!("client_error: {error}"))?;
        self.clients.insert(timeout, client.clone());
        Ok((client, trace))
    }
}

pub(super) async fn checkout(
    config: &CodexConfig,
    timeout: Duration,
) -> Result<(Client, Trace), String> {
    static POOL: OnceLock<Mutex<Pool>> = OnceLock::new();
    if let Some(client) = config.client_handle() {
        return Ok((
            client.clone(),
            Trace {
                source: "injected",
                client_cached: false,
            },
        ));
    }
    let data = config.data_dir().to_owned();
    tokio::task::spawn_blocking(move || {
        let settings = settings::read(&data).map_err(|e| format!("proxy_read_error: {e}"))?;
        let proxy = settings::effective_proxy(&settings)?;
        POOL.get_or_init(Default::default)
            .lock()
            .map_err(|_| "client_pool_error")?
            .checkout(data, settings["proxy_enabled"] == true, proxy, timeout)
    })
    .await
    .map_err(|e| format!("client_error: {e}"))?
}

// The Host supplies its existing rotating log writer. No URLs, error text, account or content.
pub(super) static LOG: OnceLock<Box<dyn Fn(serde_json::Value) + Send + Sync>> = OnceLock::new();

#[derive(Clone, Copy)]
pub struct Trace {
    source: &'static str,
    client_cached: bool,
}

impl Trace {
    pub(crate) fn record(
        self,
        phase: &'static str,
        elapsed: Duration,
        status: Option<u16>,
        error: Option<&str>,
    ) {
        let Some(log) = LOG.get() else {
            return;
        };
        let event = self.event(phase, elapsed, status, error);
        tokio::task::spawn_blocking(move || log(event));
    }

    fn event(
        self,
        phase: &'static str,
        elapsed: Duration,
        status: Option<u16>,
        error: Option<&str>,
    ) -> serde_json::Value {
        let reason = error.map(|text| {
            let lower = text.to_ascii_lowercase();
            [
                "tls handshake eof",
                "close_notify",
                "timeout",
                "timed out",
                "reset",
                "refused",
                "dns",
                "certificate",
            ]
            .into_iter()
            .find(|tag| lower.contains(tag))
            .unwrap_or("other")
        });
        json!({"ts":super::now_iso(), "proxy_source":self.source, "client_cached":self.client_cached,
            "phase":phase, "elapsed_ms":elapsed.as_millis(), "http_status":status, "failure":reason})
    }
}

#[cfg(test)]
#[path = "../../../../test/2026-12-14_Codex代理与连接/network.rs"]
mod tests;
