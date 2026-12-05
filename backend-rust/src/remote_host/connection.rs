use super::{RemoteHost, sharing};
use astrion_remote_device::{
    ExecutionPolicy,
    catalog::{Consent, Scope, Selection},
    link::{DeviceLink, RemoteWorkspace},
    session::{Binding, Environment},
};
use serde_json::{Value, json};
use std::{io, path::Path};

pub(crate) struct Candidate {
    pub target: RemoteWorkspace,
    pub pending: Option<String>,
    scope: Scope,
    link: DeviceLink,
    grant: Option<String>,
    previous_binding: Option<String>,
}
impl RemoteHost {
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
    ) -> io::Result<Value> {
        let policy: ExecutionPolicy = serde_json::from_value(info["policy"].clone())?;
        let activation = info["activation"].as_str().and_then(|s|uuid::Uuid::parse_str(s).ok()).ok_or_else(||io::Error::other("Peer did not identify the current share activation"))?;
        self.with_directory(|relay,entries| {
            let store=self.store()?;
            let current=self.live_link()?;
            if c.scope!=self.scope(workspace,root,&c.scope.conversation)? || current.identity().id!=c.link.identity().id || current.identity().relay!=c.link.identity().relay || !entries.workspaces.contains(&c.target) {return Err(io::Error::other("Remote identity or sharing changed"));}
            let mut catalog=self.0.catalog.lock().map_err(|_|io::Error::other("Catalog unavailable"))?;
            if store.binding(workspace, &c.scope.conversation)?.map(|b|b.id) != c.previous_binding { return Err(io::Error::other("Connection changed during handshake")); }
            if let Some(id)=&c.pending {catalog.decide(&store,&c.scope,id,consent,&entries.workspaces)?.ok_or_else(||io::Error::other("Connection denied"))?;}
            let grant=store.grant_for(&c.scope.source,relay,&c.target)?;
            if c.pending.is_none() && (c.grant.is_none() || grant!=c.grant) {return Err(io::Error::other("Connection grant revoked"));}
            let binding=Binding{id:uuid::Uuid::new_v4().to_string(),source:c.scope.source,relay:relay.into(),controller:current.identity().fingerprint.clone(),target:c.target,public_key:key,activation:Some(activation.to_string()),grant_id:if c.pending.is_none() || consent==Consent::Always {grant} else {None},policy,environment:Environment::default()};
            store.save_binding_for_conversation(workspace,&c.scope.conversation,&binding)?;
            Ok(json!({"success":true,"device_name":binding.target.device_name,"workspace_name":binding.target.name,"agents_md":info["agents_md"],"environment":binding.environment}))
        }).await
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
    pub(crate) fn disconnect(
        &self,
        workspace: &str,
        root: &Path,
        conversation: &str,
        expected_binding: Option<&str>,
    ) -> io::Result<()> {
        let scope = self.scope(workspace, root, conversation)?;
        let mut catalog = self
            .0
            .catalog
            .lock()
            .map_err(|_| io::Error::other("Catalog unavailable"))?;
        let store = self.store()?;
        if store.binding(workspace, conversation)?.as_ref().map(|binding| binding.id.as_str()) != expected_binding {
            return Err(io::Error::other("Remote binding changed before disconnect"));
        }
        store.disconnect_conversation(workspace, conversation)?;
        catalog.disconnect(&scope);
        Ok(())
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
        let result = link.read_workspace(&b.target, &b.public_key, &args).await?;
        self.check_binding(workspace, root, conversation, b)?;
        Ok(result)
    }
}
