mod tools;
use astrion_remote_device::{
    ExecutionPolicy,
    identity::DeviceStore,
    link::{DeviceLink, enroll},
};
use reqwest::Client;
use serde_json::json;
use std::{
    env,
    io::{self, BufRead},
    path::{Path, PathBuf},
    time::Duration,
};
#[allow(dead_code)]
#[path = "../../src/net.rs"]
mod net;

fn client() -> io::Result<Client> {
    astrion_remote_device::transport::client(net::apply(
        Client::builder(),
        net::resolve(None).as_ref(),
    ))
}
fn flag(s: &str) -> io::Result<bool> {
    match s {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(io::Error::other("Use on or off")),
    }
}
#[tokio::main]
async fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let usage = "Usage: astrion-remote [--data DIR] COMMAND\n\
        Commands:\n  pair HTTPS_ORIGIN DEVICE_NAME  (read pairing code from stdin)\n  \
        status | run | share NAME PATH | unshare ID | forget\n  \
        policy <on|off> <on|off>  (switch to full access, request single-command full access)\n\
        Example: astrion-remote policy on off";
    let first = args.next();
    if first.is_none() || first.as_deref() == Some("--help") {
        println!("{usage}");
        return Ok(());
    }
    let (dir, command) = if first.as_deref() == Some("--data") {
        (
            PathBuf::from(args.next().ok_or_else(|| io::Error::other(usage))?),
            args.next(),
        )
    } else {
        (
            std::env::home_dir()
                .ok_or_else(|| io::Error::other("Supply --data DIR"))?
                .join(".astrion/remote"),
            first,
        )
    };
    let store = DeviceStore::open(&dir)?;
    let args = args.collect::<Vec<_>>();
    let result = match (command.as_deref(), args.as_slice()) {
        (Some("pair"), [origin, name]) => {
            eprintln!("输入中转网页上的一次性配对码：");
            let mut code = String::new();
            io::stdin().lock().read_line(&mut code)?;
            json!(enroll(&client()?, &store, origin, name, "runner", code.trim()).await?)
        }
        (Some("status"), []) => {
            json!({"device":store.info()?,"policy":store.policy()?,"workspaces":store.shares()?})
        }
        (Some("share"), [name, dir]) => json!(store.add_share(name, Path::new(dir))?),
        (Some("unshare"), [id]) => json!({"removed":store.unshare(id)?}),
        (Some("policy"), [direct, single]) => {
            let policy = ExecutionPolicy {
                allow_direct: flag(direct)?,
                allow_single_full_access: flag(single)?,
            };
            store.set_policy(policy)?;
            json!(policy)
        }
        (Some("forget"), []) => {
            store.forget()?;
            json!({"forgotten":true})
        }
        (Some("run"), []) => {
            let link = DeviceLink::new(client()?, store.clone())?;
            let mut last_error = None;
            let mut tick = tokio::time::interval(Duration::from_secs(12));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    signal=tokio::signal::ctrl_c()=>{signal?;break;},
                    _=tick.tick()=>{let error=link.heartbeat(|share,args| runner_read(&store,&dir,share,args)).await.err().map(|e|e.to_string());if error!=last_error {if let Some(e)=&error{eprintln!("{e}");}last_error=error;}}
                }
            }
            return Ok(());
        }
        _ => return Err(io::Error::other(usage)),
    };
    println!("{result}");
    Ok(())
}

fn runner_read(
    store: &DeviceStore,
    data: &Path,
    share: &str,
    args: &serde_json::Value,
) -> serde_json::Value {
    let execute = || -> io::Result<serde_json::Value> {
        let workspace = store
            .shares()?
            .into_iter()
            .find(|s| s.id == share)
            .ok_or_else(|| io::Error::other("Workspace is no longer shared"))?;
        let activation = uuid::Uuid::parse_str(&workspace.activation)
            .map_err(io::Error::other)?
            .to_string();
        if args["operation"] != "workspace_info" && args["activation"] != activation {
            return Err(io::Error::other("Shared workspace changed"));
        }
        let mut result = crate::tools::shared_read(&workspace.path, data, store.policy()?, args)?;
        if !store
            .shares()?
            .iter()
            .any(|s| s.id == share && s.activation == workspace.activation)
        {
            return Err(io::Error::other(
                "Shared workspace changed during the request",
            ));
        }
        if args["operation"] == "workspace_info" {
            result["activation"] = json!(activation);
        }
        Ok(result)
    };
    execute().unwrap_or_else(|error| json!({"success":false,"error":error.to_string()}))
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/runner_activation.rs"]
mod activation_tests;
