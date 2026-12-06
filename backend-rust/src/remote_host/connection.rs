use super::{RemoteHost, browser::RETAIN_SECONDS};
use astrion_remote_device::{
    ExecutionPolicy,
    catalog::{Consent, Scope, Selection},
    link::{DeviceLink, RemoteWorkspace},
    session::{Binding, Environment},
};
use serde_json::{Value, json};
use std::{io, path::Path, time::{Duration, SystemTime, UNIX_EPOCH}};

pub(crate) struct Candidate {
    pub target: RemoteWorkspace,
    pub pending: Option<String>,
    scope: Scope,
    link: DeviceLink,
    grant: Option<String>,
    previous_binding: Option<String>,
}
impl RemoteHost {
    pub(crate) fn sign_remote_edit(
        &self,
        workspace: &str,
        root: &Path,
        conversation: &str,
        binding: &Binding,
        edit: &astrion_remote_device::edit_authorization::EditAuthorization,
    ) -> io::Result<String> {
        let link = self.check_binding(workspace, root, conversation, binding)?;
        self.store()?.sign_file_edit(link.identity(), edit)
    }

    fn live_link(&self) -> io::Result<DeviceLink> {
        self.0
            .online_link
            .lock()
            .map_err(|_| io::Error::other("Device link unavailable"))?
            .clone()
            .ok_or_else(|| io::Error::other("Device is offline"))
    }
    fn scope(&self, workspace: &str, root: &Path, conversation: &str) -> io::Result<Scope> {
        Ok(Scope {
            source: self
                .0
                .registry
                .remote_source_id(workspace, root)
                .map_err(io::Error::other)?,
            conversation: conversation.into(),
            actor: "main".into(),
        })
    }
    pub(crate) async fn select_target(
        &self,
        workspace: &str,
        root: &Path,
        conversation: &str,
        target: &str,
        expected_binding: Option<&str>,
    ) -> io::Result<Candidate> {
        self.with_directory(|relay, entries| {
            let scope = self.scope(workspace, root, conversation)?;
            let store = self.store()?;
            let mut catalog = self
                .0
                .catalog
                .lock()
                .map_err(|_| io::Error::other("Catalog unavailable"))?;
            let previous_binding = store.binding(workspace, conversation)?.map(|binding| binding.id);
            if previous_binding.as_deref() != expected_binding {
                return Err(io::Error::other("Remote binding changed during selection"));
            }
            let (peer, pending) =
                match catalog.select(&store, &scope, relay, target, &entries.workspaces)? {
                    Selection::Ask(req) => (req.workspace, Some(req.id)),
                    Selection::Allowed(ws) => (ws, None),
                    Selection::Disconnect => return Err(io::Error::other("Invalid selection")),
                };
            let grant = store.grant_for(&scope.source, relay, &peer)?;
            Ok(Candidate {
                previous_binding,
                target: peer,
                pending,
                scope,
                link: self.live_link()?,
                grant,
            })
        })
        .await
    }
    pub(crate) fn deny_candidate(&self, c: &Candidate) -> io::Result<()> {
        if let Some(id) = &c.pending {
            self.0
                .catalog
                .lock()
                .map_err(|_| io::Error::other("Catalog unavailable"))?
                .decide(&self.store()?, &c.scope, id, Consent::Deny, &[])?;
        }
        Ok(())
    }
    pub(crate) async fn handshake(&self, c: &Candidate) -> io::Result<(String, Value)> {
        let key = c.link.verify_workspace(&c.target).await?;
        let info = c
            .link
            .read_workspace(&c.target, &key, &json!({"operation":"workspace_info"}))
            .await?;
        if info["success"] != true {
            return Err(io::Error::other("Peer could not open its shared workspace"));
        }
        Ok((key, info))
    }
    pub(crate) async fn bind_target(
        &self,
        workspace: &str,
        root: &Path,
        c: Candidate,
        consent: Consent,
        key: String,
        info: &Value,
        destroy_previous: bool,
    ) -> io::Result<Value> {
        let policy: ExecutionPolicy = serde_json::from_value(info["policy"].clone())?;
        let activation = info["activation"].as_str().and_then(|s|uuid::Uuid::parse_str(s).ok()).ok_or_else(||io::Error::other("Peer did not identify the current share activation"))?;
        let activation = activation.to_string();
        let store = self.store()?;
        let matches_target = |saved: &Binding| {
            saved.source == c.scope.source && saved.controller == c.link.identity().fingerprint
                && saved.target.device == c.target.device && saved.target.fingerprint == c.target.fingerprint
                && saved.target.share == c.target.share && saved.activation.as_deref() == Some(activation.as_str())
                && (saved.worktree.is_some() || (saved.browser_available && info["browser_available"] == true) || (saved.process_available && info["process_available"] == true))
        };
        let active = store.binding(workspace, &c.scope.conversation)?
            .filter(|saved| !destroy_previous && matches_target(saved));
        let parked = store.paused_binding(workspace, &c.scope.conversation, &c.link.identity().relay, &c.target, unix_seconds())?
            .filter(matches_target);
        let mut resumed_id = None;
        if let Some(saved) = active.or(parked) {
            let browser_resumed = ((saved.browser_available && info["browser_available"] == true) || (saved.process_available && info["process_available"] == true))
                && c.link.read_workspace(&c.target, &key, &json!({
                    "operation":"browser_resume","binding_id":saved.id,"activation":activation
                })).await.is_ok_and(|reply| reply["resumed"] == true);
            let tree_valid = saved.worktree.is_some() && c.link.read_workspace(&c.target, &key, &json!({
                "operation":"worktree_check","binding_id":saved.id,"activation":activation,"worktree":saved.worktree,
            })).await.is_ok_and(|reply| reply["success"] == true);
            if browser_resumed || tree_valid { resumed_id = Some(saved.id); }
        }
        let (mut result, previous) = self.with_directory(|relay,entries| {
            let store=self.store()?;
            let current=self.live_link()?;
            if c.scope!=self.scope(workspace,root,&c.scope.conversation)? || current.identity().id!=c.link.identity().id || current.identity().relay!=c.link.identity().relay || !entries.workspaces.contains(&c.target) {return Err(io::Error::other("Remote identity or sharing changed"));}
            let mut catalog=self.0.catalog.lock().map_err(|_|io::Error::other("Catalog unavailable"))?;
            let previous = store.binding(workspace, &c.scope.conversation)?;
            if previous.as_ref().map(|b|&b.id) != c.previous_binding.as_ref() { return Err(io::Error::other("Connection changed during handshake")); }
            if let Some(id)=&c.pending {catalog.decide(&store,&c.scope,id,consent,&entries.workspaces)?.ok_or_else(||io::Error::other("Connection denied"))?;}
            let grant=store.grant_for(&c.scope.source,relay,&c.target)?;
            if c.pending.is_none() && (c.grant.is_none() || grant!=c.grant) {return Err(io::Error::other("Connection grant revoked"));}
            let resumed = if resumed_id.is_some() {
                store.take_paused_binding(workspace, &c.scope.conversation, relay, &c.target, unix_seconds())?
                    .filter(|saved| Some(&saved.id) == resumed_id.as_ref())
            } else { None };
            let same = previous.as_ref().filter(|old| Some(&old.id) == resumed_id.as_ref());
            let restored = same.or(resumed.as_ref());
            let existing_id = restored.map(|old| old.id.clone());
            let worktree = restored.and_then(|old| old.worktree.clone());
            let connection_state = if existing_id.is_some() {"resumed"} else {"new"};
            let binding=Binding{id:existing_id.unwrap_or_else(||uuid::Uuid::new_v4().to_string()),source:c.scope.source,relay:relay.into(),controller:current.identity().fingerprint.clone(),target:c.target,public_key:key,activation:Some(activation),grant_id:if c.pending.is_none() || consent==Consent::Always {grant} else {None},browser_available:info["browser_available"] == true,process_available:info["process_available"] == true,worktree,policy,environment:Environment::default()};
            if !destroy_previous && let Some(old) = previous.as_ref().filter(|old| old.id != binding.id) {
                self.park_binding(&store, workspace, &c.scope.conversation, old)?;
            }
            store.save_binding_for_conversation(workspace,&c.scope.conversation,&binding)?;
            let previous = previous.filter(|old| old.id != binding.id);
            Ok((json!({"success":true,"device_name":binding.target.device_name,"workspace_name":binding.target.name,"agents_md":info["agents_md"],"environment":binding.environment,"connection_state":connection_state,"worktree":binding.worktree}), previous))
        }).await?;
        result["previous_resources"] = json!(self.finish_browser_switch(previous, destroy_previous).await);
        Ok(result)
    }
    pub(crate) fn binding(
        &self,
        workspace: &str,
        conversation: &str,
    ) -> io::Result<Option<Binding>> {
        if !self.0.directory.join("device.sqlite3").try_exists()? {
            return Ok(None);
        }
        self.store()?.binding(workspace, conversation)
    }
    fn park_binding(
        &self, store: &astrion_remote_device::identity::DeviceStore, workspace: &str, conversation: &str, binding: &Binding,
    ) -> io::Result<()> {
        store.pause_binding(workspace, conversation, binding, unix_seconds() + RETAIN_SECONDS)
    }

    async fn browser_control(&self, binding: &Binding, operation: &str) -> io::Result<Value> {
        let link = self.live_link()?;
        if link.identity().relay != binding.relay || link.identity().fingerprint != binding.controller {
            return Err(io::Error::other("Remote identity changed"));
        }
        link.read_workspace(&binding.target, &binding.public_key, &json!({
            "operation":operation,"binding_id":binding.id,"activation":binding.activation
        })).await
    }

    pub(crate) fn active_process_bindings(&self) -> io::Result<Vec<(String, String)>> {
        let link = self.live_link()?;
        Ok(self.store()?.active_resource_bindings(&link.identity().relay, &link.identity().fingerprint)?
            .into_iter().filter(|(_, _, binding)| binding.process_available)
            .map(|(workspace, conversation, _)| (workspace, conversation)).collect())
    }

    pub(super) async fn renew_browser_bindings(&self, link: &DeviceLink, runtime: &crate::runtime::Runtime) {
        let period = Duration::from_secs(20);
        let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticks.tick().await;
            let children = runtime.remote_child_targets().into_iter().filter(|binding| {
                binding.relay == link.identity().relay && binding.controller == link.identity().fingerprint
            }).collect::<Vec<_>>();
            if !children.is_empty() && let Ok(directory) = link.account_directory().await
                && let Some(devices) = &directory.devices
            {
                for binding in children {
                    if devices.iter().any(|device| device.device == binding.target.device && device.online)
                        && !directory.workspaces.iter().any(|target| target.device == binding.target.device && target.share == binding.target.share)
                    {
                        let _ = runtime.stop_remote_children(&binding.id, true);
                    }
                }
            }
            let Ok(bindings) = self.store().and_then(|store| {
                store.active_resource_bindings(&link.identity().relay, &link.identity().fingerprint)
            }) else { continue; };
            let mut renewals = tokio::task::JoinSet::new();
            for (workspace, conversation, binding) in bindings {
                if !runtime.web_metadata(&workspace, &conversation).is_ok_and(|metadata| {
                    binding.process_available || (metadata["browser_tools_enabled"] == true && metadata["pending_browser_tools"] != "off")
                }) { continue; }
                // Leave capacity for interactive tools and panel refreshes.
                if renewals.len() >= 2 {
                    renewals.join_next().await;
                }
                let host = self.clone();
                renewals.spawn(async move {
                    let _ = host.browser_control(&binding, "browser_keepalive").await;
                });
            }
            while renewals.join_next().await.is_some() {}
        }
    }

    async fn destroy_browser(&self, binding: &Binding) -> bool {
        let wait = async {
            loop {
                let reply = self.browser_control(binding, "browser_release").await?;
                if reply["pending"] != true {
                    return Ok::<_, io::Error>(reply["success"] == true);
                }
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        };
        matches!(tokio::time::timeout(Duration::from_secs(18), wait).await, Ok(Ok(true)))
    }

    pub(crate) fn release_browser_once(&self, binding: Binding) {
        if !binding.browser_available { return; }
        let host = self.clone();
        tokio::spawn(async move { let _ = host.browser_control(&binding, "browser_close_tabs").await; });
    }

    pub(crate) fn release_browser(&self, binding: Binding) {
        if !binding.browser_available && !binding.process_available { return; }
        let host = self.clone();
        tokio::spawn(async move {
            let retry = async {
                while !host.destroy_browser(&binding).await {
                    tokio::time::sleep(Duration::from_secs(20)).await;
                }
            };
            let _ = tokio::time::timeout(Duration::from_secs(RETAIN_SECONDS), retry).await;
        });
    }

    pub(crate) async fn finish_browser_switch(&self, previous: Option<Binding>, destroy: bool) -> &'static str {
        let Some(previous) = previous else { return "none"; };
        if !previous.browser_available && !previous.process_available {
            return match (previous.worktree.is_some(), destroy) {
                (false, _) => "none",
                (true, true) => "destroyed",
                (true, false) => "paused",
            };
        }
        if destroy {
            self.mark_process_notices(&previous.id, false);
            if self.destroy_browser(&previous).await {
                return "destroyed";
            }
            self.release_browser(previous);
            return "destroy_pending";
        }
        let _ = self.browser_control(&previous, "browser_pause").await;
        "paused"
    }

    pub(crate) fn disconnect(
        &self,
        workspace: &str,
        root: &Path,
        conversation: &str,
        expected_binding: Option<&str>,
        destroy_previous: bool,
    ) -> io::Result<Option<Binding>> {
        let scope = self.scope(workspace, root, conversation)?;
        let mut catalog = self
            .0
            .catalog
            .lock()
            .map_err(|_| io::Error::other("Catalog unavailable"))?;
        let store = self.store()?;
        let previous = store.binding(workspace, conversation)?;
        if previous.as_ref().map(|binding| binding.id.as_str()) != expected_binding {
            return Err(io::Error::other("Remote binding changed before disconnect"));
        }
        if !destroy_previous && let Some(previous) = previous.as_ref() {
            self.park_binding(&store, workspace, conversation, previous)?;
        }
        store.disconnect_conversation(workspace, conversation)?;
        catalog.disconnect(&scope);
        Ok(previous)
    }
    pub(crate) fn manual_disconnect(
        &self,
        workspace: &str,
        root: &Path,
        conversation: &str,
        expected_id: &str,
    ) -> io::Result<bool> {
        let scope = self.scope(workspace, root, conversation)?;
        let mut catalog = self
            .0
            .catalog
            .lock()
            .map_err(|_| io::Error::other("Catalog unavailable"))?;
        let store = self.store()?;
        let Some(expected) = store.binding(workspace, conversation)? else {
            return Ok(false);
        };
        if expected.id != expected_id
            || !store.manual_disconnect(workspace, conversation, &expected)?
        {
            return Ok(false);
        }
        catalog.disconnect(&scope);
        self.mark_process_notices(&expected.id, false);
        self.release_browser(expected);
        Ok(true)
    }
    pub(crate) fn existing_store(
        &self,
    ) -> io::Result<Option<astrion_remote_device::identity::DeviceStore>> {
        if self.0.directory.join("device.sqlite3").try_exists()? {
            self.store().map(Some)
        } else {
            Ok(None)
        }
    }
    pub(super) fn check_binding(
        &self,
        workspace: &str,
        root: &Path,
        conversation: &str,
        b: &Binding,
    ) -> io::Result<DeviceLink> {
        let store = self.store()?;
        let link = self.live_link()?;
        if self.scope(workspace, root, conversation)?.source != b.source
            || store.binding(workspace, conversation)?.as_ref() != Some(b)
            || link.identity().relay != b.relay
            || link.identity().fingerprint != b.controller
            || (b.grant_id.is_some()
                && store.grant_for(&b.source, &b.relay, &b.target)? != b.grant_id)
        {
            return Err(io::Error::other(
                "Remote connection changed or its permission was revoked",
            ));
        }
        Ok(link)
    }
    pub(crate) fn check_pinned_binding(&self, workspace: &str, root: &Path, conversation: &str, binding: &Binding) -> io::Result<()> {
        let store = self.store()?;
        let same = |saved: &Binding| saved.id == binding.id && saved.activation == binding.activation
            && saved.relay == binding.relay && saved.controller == binding.controller
            && saved.target.device == binding.target.device && saved.target.share == binding.target.share
            && saved.public_key == binding.public_key;
        if self.scope(workspace, root, conversation)?.source != binding.source
            || binding.grant_id.is_some() && store.grant_for(&binding.source, &binding.relay, &binding.target)? != binding.grant_id
            || !store.binding(workspace, conversation)?.as_ref().is_some_and(same)
                && !store.paused_binding(workspace, conversation, &binding.relay, &binding.target, unix_seconds())?.as_ref().is_some_and(same)
        {
            return Err(io::Error::other("子智能体的原远程连接已经结束或撤权。"));
        }
        Ok(())
    }

    pub(crate) async fn request_pinned(
        &self, workspace: &str, root: &Path, conversation: &str, parent: &Binding, child: &Binding,
        mut request: Value, approval: Option<astrion_remote_device::edit_authorization::EditAuthorization>,
    ) -> io::Result<Value> {
        self.check_pinned_binding(workspace, root, conversation, parent)?;
        let link = self.live_link()?;
        if link.identity().relay != parent.relay || link.identity().fingerprint != parent.controller {
            return Err(io::Error::other("Remote identity changed"));
        }
        request["binding_id"] = json!(child.id);
        request["activation"] = json!(child.activation);
        request["worktree"] = json!(child.worktree);
        request["environment"] = json!(child.environment);
        if let Some(approval) = approval {
            request["workspace_name"] = json!(child.target.name);
            request["signature"] = json!(self.store()?.sign_file_edit(link.identity(), &approval)?);
            request["authorization"] = json!(approval);
        }
        let result = link.read_workspace(&parent.target, &parent.public_key, &request).await?;
        self.check_pinned_binding(workspace, root, conversation, parent)?;
        Ok(result)
    }

    pub(crate) fn select_worktree(
        &self, workspace: &str, root: &Path, conversation: &str, binding: &Binding, worktree: Option<String>,
    ) -> io::Result<()> {
        self.check_binding(workspace, root, conversation, binding)?;
        if !self.store()?.replace_worktree(workspace, conversation, binding, worktree)? {
            return Err(io::Error::other("连接已变更，未切换当前工作树。"));
        }
        Ok(())
    }

    pub(crate) async fn request_bound(
        &self,
        workspace: &str,
        root: &Path,
        conversation: &str,
        b: &Binding,
        args: &Value,
    ) -> io::Result<Value> {
        let link = self.check_binding(workspace, root, conversation, b)?;
        let mut args = args.clone();
        args["activation"] = json!(b.activation);
        if b.worktree.is_some() {
            args["worktree"] = json!(b.worktree);
        }
        let mut reply = link.read_workspace(&b.target, &b.public_key, &args).await;
        if is_project_mutation(&args)
            && reply.as_ref().map_or(true, |value| value["error_code"] == "remote_outcome_unknown")
            && self.check_binding(workspace, root, conversation, b).is_ok()
        {
            use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
            let probe = json!({"operation":"project_receipt_status","binding_id":b.id,
                "activation":b.activation,"environment":b.environment,"operation_id":args["operation_id"],
                "digest":URL_SAFE_NO_PAD.encode(astrion_remote_device::project_call_hash(&args)?)});
            if let Ok(saved) = link.read_workspace(&b.target, &b.public_key, &probe).await
                && saved["status"] == "recorded" && saved["result"]["success"].is_boolean()
            {
                reply = Ok(saved["result"].clone());
            }
        }
        // A lost reply or a withdrawn binding cannot prove the target did not commit.
        // Recheck before exposing any content from the old binding, including a cached receipt.
        let result = reply.and_then(|reply| {
            self.check_binding(workspace, root, conversation, b)?;
            Ok(reply)
        });
        bound_reply(&args, result)
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn bound_reply(request: &Value, result: io::Result<Value>) -> io::Result<Value> {
    match result {
        Err(_) if is_project_mutation(request) => {
            Ok(json!({"success":false,"error_code":"remote_outcome_unknown",
                "error":"远端写入结果尚未确认，请先读取原目标核对内容。"}))
        }
        result => result,
    }
}

fn is_project_mutation(request: &Value) -> bool {
    matches!(request["operation"].as_str(), Some(crate::knowledge::UPDATE_PROJECT_MEMORY | "write_file" | "edit_file" | "create_skill" | "enter_worktree" | "exit_worktree"))
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/bound_reply.rs"]
mod reply_tests;
