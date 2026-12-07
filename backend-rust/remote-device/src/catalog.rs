use crate::{DISCONNECT, identity::DeviceStore, link::RemoteWorkspace};
use rusqlite::params;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const LIST: &str = "list_remote_workspaces";
pub const CONNECT: &str = "connect_remote_workspace";
const LIST_TTL: Duration = Duration::from_secs(300);

/// These definitions depend only on the user's feature setting. Listing, entering
/// and leaving targets never rewrite either schema or the other tools' definitions.
pub fn definitions() -> [Value; 2] {
    [
        json!({"type":"function","function":{"name":LIST,"description":"列出同一 Relay 账号下的其他已配对设备及在线状态。仅在线设备已开放的工作区提供本次对话可用的 target。","parameters":{"type":"object","properties":{"intent":{"type":"string"}},"required":["intent"],"additionalProperties":false}}}),
        json!({"type":"function","function":{"name":CONNECT,"description":"连接或切换到列表中的远程工作区。首次连接前阅读内置技能 remote-workspace-guide。首次授权由用户决定。传 @disconnect 返回本机工作区。","parameters":{"type":"object","properties":{"intent":{"type":"string"},"target":{"type":"string","description":"本次列表返回的 target，或 @disconnect"},"destroy_previous":{"type":"boolean","description":"切回本机或切换目标时，true 销毁原连接的资源，false 保留 30 分钟，默认 false。"}},"required":["intent","target"],"additionalProperties":false}}}),
    ]
}
#[derive(Clone, Hash, PartialEq, Eq, Debug)]
pub struct Scope {
    pub source: String,
    pub conversation: String,
    pub actor: String,
}
#[derive(Clone, Serialize)]
pub struct Offer {
    pub target: String,
    pub workspace: RemoteWorkspace,
    pub remembered: bool,
}
#[derive(Clone)]
pub struct Requested {
    pub id: String,
    pub scope: Scope,
    pub relay: String,
    pub workspace: RemoteWorkspace,
    pub target: String,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    Once,
    Always,
    Deny,
}
pub enum Selection {
    Disconnect,
    Ask(Requested),
    Allowed(RemoteWorkspace),
}
struct Listing {
    time: Instant,
    relay: String,
    offers: Vec<Offer>,
}
#[derive(Default)]
pub struct Catalog {
    lists: HashMap<Scope, Listing>,
    pending: HashMap<String, Requested>,
}

fn denied() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "List the available remote workspaces again",
    )
}
fn same(a: &RemoteWorkspace, b: &RemoteWorkspace) -> bool {
    a.device == b.device && a.fingerprint == b.fingerprint && a.share == b.share
}
#[derive(Serialize)]
pub struct RememberedGrant {
    pub id: String,
    pub source: String,
    pub device_name: String,
    pub workspace_name: String,
}

impl DeviceStore {
    pub fn grants(&self) -> io::Result<Vec<RememberedGrant>> {
        let db = self.db()?;
        let mut stmt = db.prepare("SELECT id,source,device_name,workspace_name FROM grant_labels ORDER BY source,device_name,workspace_name,id").map_err(io::Error::other)?;
        stmt.query_map([], |row| {
            Ok(RememberedGrant {
                id: row.get(0)?,
                source: row.get(1)?,
                device_name: row.get(2)?,
                workspace_name: row.get(3)?,
            })
        })
        .map_err(io::Error::other)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(io::Error::other)
    }

    fn remembered(&self, source: &str, relay: &str, ws: &RemoteWorkspace) -> io::Result<bool> {
        self.db()?.query_row("SELECT EXISTS(SELECT 1 FROM grants WHERE source=? AND relay=? AND peer_key=? AND share=?)",params![source,relay,ws.fingerprint,ws.share],|r|r.get(0)).map_err(io::Error::other)
    }
    pub fn clear_grants(&self, source: &str) -> io::Result<()> {
        self.db()?
            .execute("DELETE FROM grants WHERE source=?", [source])
            .map_err(io::Error::other)?;
        Ok(())
    }
}
impl Catalog {
    pub fn list(
        &mut self,
        store: &DeviceStore,
        scope: &Scope,
        relay: &str,
        available: Vec<RemoteWorkspace>,
    ) -> io::Result<Vec<Offer>> {
        self.lists.retain(|_, list| list.time.elapsed() < LIST_TTL);
        self.pending
            .retain(|_, req| self.lists.contains_key(&req.scope) && &req.scope != scope);
        if self.lists.len() >= 1024 && !self.lists.contains_key(scope) {
            return Err(io::Error::other("Too many active remote workspace lists"));
        }
        let offers = available
            .into_iter()
            .map(|workspace| {
                Ok(Offer {
                    target: Uuid::new_v4().simple().to_string(),
                    remembered: store.remembered(&scope.source, relay, &workspace)?,
                    workspace,
                })
            })
            .collect::<io::Result<Vec<_>>>()?;
        self.lists.insert(
            scope.clone(),
            Listing {
                time: Instant::now(),
                relay: relay.into(),
                offers: offers.clone(),
            },
        );
        Ok(offers)
    }
    fn lookup(
        &self,
        scope: &Scope,
        relay: &str,
        target: &str,
        available: &[RemoteWorkspace],
    ) -> io::Result<RemoteWorkspace> {
        let list = self
            .lists
            .get(scope)
            .filter(|list| list.time.elapsed() < LIST_TTL && list.relay == relay)
            .ok_or_else(denied)?;
        let issued = list
            .offers
            .iter()
            .find(|offer| offer.target == target)
            .ok_or_else(denied)?;
        available
            .iter()
            .find(|ws| same(ws, &issued.workspace))
            .cloned()
            .ok_or_else(denied)
    }
    pub fn select(
        &mut self,
        store: &DeviceStore,
        scope: &Scope,
        relay: &str,
        target: &str,
        available: &[RemoteWorkspace],
    ) -> io::Result<Selection> {
        if target == DISCONNECT {
            self.disconnect(scope);
            return Ok(Selection::Disconnect);
        }
        let workspace = self.lookup(scope, relay, target, available)?;
        if store.remembered(&scope.source, relay, &workspace)? {
            return Ok(Selection::Allowed(workspace));
        }
        self.pending.retain(|_, req| &req.scope != scope);
        let req = Requested {
            id: Uuid::new_v4().to_string(),
            scope: scope.clone(),
            relay: relay.into(),
            workspace,
            target: target.into(),
        };
        self.pending.insert(req.id.clone(), req.clone());
        Ok(Selection::Ask(req))
    }
    /// Call only after the trusted user-facing decision, never with model input.
    pub fn decide(
        &mut self,
        store: &DeviceStore,
        scope: &Scope,
        id: &str,
        consent: Consent,
        available: &[RemoteWorkspace],
    ) -> io::Result<Option<RemoteWorkspace>> {
        if !self.pending.get(id).is_some_and(|req| &req.scope == scope) {
            return Err(denied());
        }
        let req = self.pending.remove(id).ok_or_else(denied)?;
        if consent == Consent::Deny {
            return Ok(None);
        }
        let target = self.lookup(scope, &req.relay, &req.target, available)?;
        if consent == Consent::Always {
            let mut db = store.db()?;
            let tx = db.transaction().map_err(io::Error::other)?;
            tx.execute(
                "INSERT OR IGNORE INTO grants VALUES(?,?,?,?)",
                params![scope.source, req.relay, target.fingerprint, target.share],
            )
            .map_err(io::Error::other)?;
            tx.execute(
                "INSERT INTO grant_labels(source,relay,peer_key,share,device_name,workspace_name)
                VALUES(?,?,?,?,?,?) ON CONFLICT(source,relay,peer_key,share) DO UPDATE SET
                device_name=excluded.device_name,workspace_name=excluded.workspace_name",
                params![
                    scope.source,
                    req.relay,
                    target.fingerprint,
                    target.share,
                    target.device_name,
                    target.name
                ],
            )
            .map_err(io::Error::other)?;
            tx.commit().map_err(io::Error::other)?;
        }
        Ok(Some(target))
    }
    /// An approval dialog opened in another conversation before revocation must
    /// not be able to recreate the permission from a delayed user response.
    pub fn revoke_grant(&mut self, store: &DeviceStore, id: &str) -> io::Result<bool> {
        let revoked = {
            use rusqlite::OptionalExtension;
            let mut db = store.db()?;
            let tx = db.transaction().map_err(io::Error::other)?;
            let revoked = tx
                .query_row(
                    "DELETE FROM grants WHERE (source,relay,peer_key,share) IN
                 (SELECT source,relay,peer_key,share FROM grant_labels WHERE id=?)
                 RETURNING source,relay,peer_key,share",
                    [id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    },
                )
                .optional()
                .map_err(io::Error::other)?;
            if revoked.is_some() {
                tx.execute("INSERT OR IGNORE INTO remote_disconnect_notices(workspace,conversation,id,device,label)
                    SELECT workspace,conversation,'revoked:' || json_extract(binding,'$.id'),json_extract(binding,'$.target.device_name'),json_extract(binding,'$.target.name')
                    FROM remote_bindings WHERE json_extract(binding,'$.grant_id')=?",[id]).map_err(io::Error::other)?;
            }
            tx.commit().map_err(io::Error::other)?;
            revoked
        };
        let Some((source, relay, fingerprint, share)) = revoked else {
            return Ok(false);
        };
        self.pending.retain(|_, request| {
            !(request.scope.source == source
                && request.relay == relay
                && request.workspace.fingerprint == fingerprint
                && request.workspace.share == share)
        });
        Ok(true)
    }

    pub fn disconnect(&mut self, scope: &Scope) {
        self.lists.remove(scope);
        self.pending.retain(|_, req| &req.scope != scope);
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/catalog.rs"]
mod tests;
