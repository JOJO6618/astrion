mod tools;
#[allow(dead_code, unused_imports)]
#[path = "../../src/process_runtime/mod.rs"]
mod process_runtime;
use tools::shared_process::{self, ProcessSessions};
#[allow(dead_code)]
#[path = "../../src/project_git/view.rs"]
mod project_git;
#[allow(dead_code)]
#[path = "../../src/worktree/core.rs"]
mod worktree;
#[allow(dead_code, unused_imports)]
mod knowledge {
    include!("../../src/knowledge/project_tools.rs");
}
use astrion_remote_device::{
    ExecutionPolicy,
    identity::DeviceStore,
    link::{DeviceLink, enroll},
};
use reqwest::Client;
use serde_json::json;
use uuid::Uuid;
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
            process_runtime::data_guard::initialize(&dir, &dir.join("deploy"), &[])?;
            let link = DeviceLink::new(client()?, store.clone())?;
            let processes = ProcessSessions::default();
            processes.configure(&dir.join("deploy"), &dir)?;
            let mut last_error = None;
            let mut tick = tokio::time::interval(Duration::from_secs(3));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    signal=tokio::signal::ctrl_c()=>{signal?;break;},
                    _ = tick.tick() => {
                        if let Ok(shares) = store.shares() {
                            processes.reap(|_, share, activation, root| !shares.iter().any(|item| {
                                item.id == share && item.path == *root && Uuid::parse_str(&item.activation).ok() == Some(activation)
                            }));
                        }
                        let error = link.heartbeat(|share, args| runner_read_with_processes(&store, &dir, share, args, Some(&processes)))
                            .await.err().map(|error| error.to_string());
                        if error != last_error {
                            if let Some(error) = &error { eprintln!("{error}"); }
                            last_error = error;
                        }
                    }
                }
            }
            processes.reap(|_, _, _, _| true);
            return Ok(());
        }
        _ => return Err(io::Error::other(usage)),
    };
    println!("{result}");
    Ok(())
}

#[cfg(test)]
fn runner_read(store: &DeviceStore, data: &Path, share: &str, args: &serde_json::Value) -> serde_json::Value {
    runner_read_with_processes(store, data, share, args, None)
}

fn runner_read_with_processes(
    store: &DeviceStore,
    data: &Path,
    share: &str,
    args: &serde_json::Value,
    processes: Option<&ProcessSessions>,
) -> serde_json::Value {
    let execute = || -> io::Result<serde_json::Value> {
        let revoked = || json!({"success":false,"error_code":"remote_publication_revoked","error":"Shared workspace changed"});
        let Some(workspace) = store.shares()?.into_iter().find(|s| s.id == share) else { return Ok(revoked()); };
        let activation = Uuid::parse_str(&workspace.activation).map_err(io::Error::other)?;
        let operation = args["operation"].as_str().unwrap_or_default();
        if operation != "workspace_info" && args["activation"] != activation.to_string() {
            return Ok(revoked());
        }
        let mut result = if shared_process::handles(operation) || shared_process::controls(operation) {
            let processes = processes.ok_or_else(|| io::Error::other("远程进程服务不可用。"))?;
            processes.execute(store, share, &workspace.path, data, share, activation, args)?
        } else if operation == "create_skill" {
            crate::tools::shared_archive_skill(store, share, true, args, |source| {
                let execution = crate::tools::shared_worktree::execution_root(&workspace.path, args)?;
                if args["environment"]["execution_mode"] != "direct" && let Some(guard) = process_runtime::data_guard::current() {
                    guard.check_tree(&execution.join(source))?;
                }
                let id = crate::tools::skill_archive::archive(&execution, data, source, &data.join("agentskills"))?;
                Ok(json!({"success":true,"skill_name":id,"summary":format!("已归档技能 {id}。")}))
            })?
        } else {
            crate::tools::shared_project(&workspace.path, data, store, share, true, args)?
        };
        if !store
            .shares()?
            .iter()
            .any(|s| s.id == share && s.activation == workspace.activation)
        {
            return Ok(revoked());
        }
        if args["operation"] == "workspace_info" {
            result["activation"] = json!(activation);
            result["process_available"] = json!(processes.is_some_and(ProcessSessions::available));
        }
        Ok(result)
    };
    execute().unwrap_or_else(|error| json!({"success":false,"error":error.to_string()}))
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/runner_activation.rs"]
mod activation_tests;
