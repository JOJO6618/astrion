use crate::{ExecutionPolicy, identity::DeviceStore, link::RemoteWorkspace};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Environment {
    pub execution_mode: String,
    pub network_access: String,
}
impl Default for Environment {
    fn default() -> Self {
        Self {
            execution_mode: "sandbox".into(),
            network_access: "restricted".into(),
        }
    }
}
impl Environment {
    pub fn check(&self, policy: ExecutionPolicy) -> io::Result<()> {
        if !matches!(self.execution_mode.as_str(), "sandbox" | "direct")
            || !matches!(self.network_access.as_str(), "restricted" | "full")
        {
            return Err(io::Error::other("Invalid remote environment"));
        }
        policy.check(self.execution_mode == "direct", false)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Binding {
    pub id: String,
    pub source: String,
    pub relay: String,
    pub controller: String,
    pub target: RemoteWorkspace,
    pub public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<String>,
    pub grant_id: Option<String>,
    #[serde(default, skip_serializing_if = "browser_unavailable")]
    pub browser_available: bool,
    #[serde(default, skip_serializing_if = "browser_unavailable")]
    pub process_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    pub policy: ExecutionPolicy,
    pub environment: Environment,
}
fn browser_unavailable(value: &bool) -> bool { !value }

impl DeviceStore {
    pub fn binding(&self, workspace: &str, conversation: &str) -> io::Result<Option<Binding>> {
        let raw: Option<String> = self
            .db()?
            .query_row(
                "SELECT binding FROM remote_bindings WHERE workspace=? AND conversation=?",
                params![workspace, conversation],
                |r| r.get(0),
            )
            .optional()
            .map_err(io::Error::other)?;
        raw.map(|s| serde_json::from_str(&s).map_err(io::Error::other))
            .transpose()
    }
    pub fn save_binding_for_conversation(
        &self,
        workspace: &str,
        conversation: &str,
        binding: &Binding,
    ) -> io::Result<()> {
        self.db()?.execute("INSERT INTO remote_bindings VALUES(?,?,?) ON CONFLICT(workspace,conversation) DO UPDATE SET binding=excluded.binding",params![workspace,conversation,serde_json::to_string(binding)?]).map_err(io::Error::other)?;
        Ok(())
    }
    pub fn pause_binding(
        &self, workspace: &str, conversation: &str, binding: &Binding, expires: u64,
    ) -> io::Result<()> {
        let db = self.db()?;
        db.execute("INSERT INTO paused_remote_bindings VALUES(?,?,?,?,?,?,?)
            ON CONFLICT(workspace,conversation,relay,peer_key,share) DO UPDATE SET binding=excluded.binding,expires=excluded.expires",
            params![workspace,conversation,binding.relay,binding.target.fingerprint,binding.target.share,serde_json::to_string(binding)?,expires],
        ).map_err(io::Error::other)?;
        Ok(())
    }
    pub fn paused_binding(
        &self, workspace: &str, conversation: &str, relay: &str, target: &RemoteWorkspace, now: u64,
    ) -> io::Result<Option<Binding>> {
        let raw: Option<String> = self.db()?.query_row("SELECT binding FROM paused_remote_bindings
            WHERE workspace=? AND conversation=? AND relay=? AND peer_key=? AND share=? AND expires>?",
            params![workspace,conversation,relay,target.fingerprint,target.share,now], |row| row.get(0),
        ).optional().map_err(io::Error::other)?;
        raw.map(|value| serde_json::from_str(&value).map_err(io::Error::other)).transpose()
    }

    pub fn take_paused_binding(
        &self, workspace: &str, conversation: &str, relay: &str, target: &RemoteWorkspace, now: u64,
    ) -> io::Result<Option<Binding>> {
        let db = self.db()?;
        db.execute("DELETE FROM paused_remote_bindings WHERE expires<=?", [now]).map_err(io::Error::other)?;
        let raw: Option<String> = db.query_row("DELETE FROM paused_remote_bindings
            WHERE workspace=? AND conversation=? AND relay=? AND peer_key=? AND share=? RETURNING binding",
            params![workspace,conversation,relay,target.fingerprint,target.share], |row| row.get(0),
        ).optional().map_err(io::Error::other)?;
        raw.map(|value| serde_json::from_str(&value).map_err(io::Error::other)).transpose()
    }
    pub fn active_resource_bindings(&self, relay: &str, controller: &str) -> io::Result<Vec<(String, String, Binding)>> {
        let db = self.db()?;
        let mut query = db.prepare("SELECT workspace, conversation, binding FROM remote_bindings
            WHERE (json_extract(binding,'$.browser_available')=1 OR json_extract(binding,'$.process_available')=1)
            AND json_extract(binding,'$.relay')=?1 AND json_extract(binding,'$.controller')=?2
            AND (json_extract(binding,'$.grant_id') IS NULL OR EXISTS (
                SELECT 1 FROM grant_labels WHERE id=json_extract(binding,'$.grant_id')
            ))").map_err(io::Error::other)?;
        let rows = query.query_map(params![relay, controller], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        }).map_err(io::Error::other)?;
        rows.map(|row| {
            let (workspace, conversation, binding) = row.map_err(io::Error::other)?;
            Ok((workspace, conversation, serde_json::from_str(&binding)?))
        }).collect()

    }

    pub fn browser_bindings_for_grant(&self, grant: &str) -> io::Result<Vec<Binding>> {
        let db = self.db()?;
        let mut query = db.prepare("SELECT binding FROM remote_bindings WHERE json_extract(binding,'$.grant_id')=?1
            UNION SELECT binding FROM paused_remote_bindings WHERE json_extract(binding,'$.grant_id')=?1")
            .map_err(io::Error::other)?;
        let values = query.query_map([grant], |row| row.get::<_,String>(0)).map_err(io::Error::other)?;
        values.map(|value| serde_json::from_str(&value.map_err(io::Error::other)?).map_err(io::Error::other)).collect()
    }
    pub fn discard_paused_grant(&self, grant: &str) -> io::Result<()> {
        self.db()?.execute("DELETE FROM paused_remote_bindings WHERE json_extract(binding,'$.grant_id')=?", [grant])
            .map_err(io::Error::other)?;
        Ok(())
    }

    /// Compare the complete saved snapshot so simultaneous edits and reconnects cannot overwrite one another.
    pub fn replace_environment(
        &self,
        workspace: &str,
        conversation: &str,
        expected: &Binding,
        environment: Environment,
        policy: ExecutionPolicy,
    ) -> io::Result<Option<Binding>> {
        environment.check(policy)?;
        let updated = Binding {
            environment,
            policy,
            ..expected.clone()
        };
        let changed = self.db()?.execute(
            "UPDATE remote_bindings SET binding=?1 WHERE workspace=?2 AND conversation=?3 AND binding=?4
             AND (?5 IS NULL OR EXISTS (SELECT 1 FROM grant_labels WHERE id=?5 AND source=?6 AND relay=?7 AND peer_key=?8 AND share=?9))",
            params![serde_json::to_string(&updated)?, workspace, conversation, serde_json::to_string(expected)?, expected.grant_id, expected.source, expected.relay, expected.target.fingerprint, expected.target.share],
        ).map_err(io::Error::other)?;
        Ok((changed == 1).then_some(updated))
    }
    pub fn replace_worktree(
        &self, workspace: &str, conversation: &str, expected: &Binding, worktree: Option<String>,
    ) -> io::Result<bool> {
        let updated = Binding { worktree, ..expected.clone() };
        let changed = self.db()?.execute(
            "UPDATE remote_bindings SET binding=?1 WHERE workspace=?2 AND conversation=?3 AND binding=?4
             AND (?5 IS NULL OR EXISTS (SELECT 1 FROM grant_labels WHERE id=?5))",
            params![serde_json::to_string(&updated)?, workspace, conversation, serde_json::to_string(expected)?, expected.grant_id],
        ).map_err(io::Error::other)?;
        Ok(changed == 1)
    }
    pub fn disconnect_conversation(&self, workspace: &str, conversation: &str) -> io::Result<()> {
        self.db()?
            .execute(
                "DELETE FROM remote_bindings WHERE workspace=? AND conversation=?",
                params![workspace, conversation],
            )
            .map_err(io::Error::other)?;
        Ok(())
    }
    pub fn manual_disconnect(
        &self,
        workspace: &str,
        conversation: &str,
        expected: &Binding,
    ) -> io::Result<bool> {
        let mut db = self.db()?;
        let tx = db.transaction().map_err(io::Error::other)?;
        let removed = tx
            .execute(
                "DELETE FROM remote_bindings WHERE workspace=? AND conversation=? AND binding=?",
                params![workspace, conversation, serde_json::to_string(expected)?],
            )
            .map_err(io::Error::other)?;
        if removed == 1 {
            tx.execute(
                "INSERT INTO remote_disconnect_notices VALUES(?,?,?,?,?)",
                params![
                    workspace,
                    conversation,
                    expected.id,
                    expected.target.device_name,
                    expected.target.name
                ],
            )
            .map_err(io::Error::other)?;
        }
        tx.commit().map_err(io::Error::other)?;
        Ok(removed == 1)
    }
    pub fn pending_notice_destinations(&self) -> io::Result<Vec<(String, String)>> {
        let db = self.db()?;
        let mut query = db
            .prepare("SELECT DISTINCT workspace, conversation FROM remote_disconnect_notices")
            .map_err(io::Error::other)?;
        query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(io::Error::other)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(io::Error::other)
    }
    pub fn next_disconnect_notice(
        &self,
        workspace: &str,
        conversation: &str,
    ) -> io::Result<Option<(String, String, String)>> {
        self.db()?.query_row("SELECT id, device, label FROM remote_disconnect_notices WHERE workspace=? AND conversation=? ORDER BY rowid LIMIT 1",params![workspace,conversation],|row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).optional().map_err(io::Error::other)
    }
    pub fn acknowledge_disconnect(&self, id: &str) -> io::Result<()> {
        self.db()?
            .execute("DELETE FROM remote_disconnect_notices WHERE id=?", [id])
            .map_err(io::Error::other)?;
        Ok(())
    }
    pub fn grant_for(
        &self,
        source: &str,
        relay: &str,
        target: &RemoteWorkspace,
    ) -> io::Result<Option<String>> {
        self.db()?
            .query_row(
                "SELECT id FROM grant_labels WHERE source=? AND relay=? AND peer_key=? AND share=?",
                params![source, relay, target.fingerprint, target.share],
                |r| r.get(0),
            )
            .optional()
            .map_err(io::Error::other)
    }
}
