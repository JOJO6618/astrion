//! Target-owned pre-read versions and replay receipts for project tool calls.
use crate::{ExecutionPolicy, identity::DeviceStore, session::Environment};
use ring::digest::{SHA256, digest};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::io;
use uuid::Uuid;

fn invalid() -> io::Error {
    io::Error::other("Invalid remote project operation context")
}

/// Retain the digest used by existing topic receipts. File receipts additionally bind
/// the expected file version and the permitted execution environment.
pub fn project_call_hash(request: &Value) -> io::Result<ring::digest::Digest> {
    let mut fields = if matches!(request["operation"].as_str(), Some("write_file" | "edit_file")) {
        json!([request["operation"],request["arguments"],request["environment"],request["authorization"]["expected"]])
    } else { json!([request["operation"],request["arguments"]]) };
    if let Some(worktree) = request["worktree"].as_str() {
        fields.as_array_mut().expect("project call fields").push(json!(worktree));
    }
    Ok(digest(&SHA256, &serde_json::to_vec(&fields)?))
}

impl DeviceStore {
    /// The receiving link supplies the authenticated peer and recipient. Caller input only
    /// identifies a binding within that peer, share and publication generation.
    pub fn project_call(
        &self,
        share: &str,
        request: &Value,
        topic: &str,
        mutation: bool,
        runner: bool,
        apply: impl FnOnce(Value) -> io::Result<(Value, Value)>,
    ) -> io::Result<Value> {
        let peer = request["_peer"].as_str().ok_or_else(invalid)?;
        let device = request["_recipient"].as_str().ok_or_else(invalid)?;
        let parse_id = |field: &str| {
            Uuid::parse_str(request[field].as_str().ok_or_else(invalid)?).map_err(|_| invalid())
        };
        let binding = parse_id("binding_id")?;
        let activation = parse_id("activation")?;
        let environment: Environment = serde_json::from_value(request["environment"].clone())?;
        let scope = serde_json::to_string(&(
            peer,
            device,
            share,
            activation.to_string(),
            binding.to_string(),
        ))?;
        let mut db = self.db()?;
        let check = |db: &Connection| -> io::Result<()> {
            let policy = db.query_row("SELECT direct,single FROM policy JOIN identity USING(slot) WHERE identity.id=?", [device], |r| {
                Ok(ExecutionPolicy { allow_direct:r.get(0)?, allow_single_full_access:r.get(1)? })
            }).map_err(io::Error::other)?;
            environment.check(policy)?;
            if runner {
                let active: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM shares s LEFT JOIN runner_share_ids p USING(path) WHERE COALESCE(p.id,s.id)=? AND s.id=?)", params![share, activation.simple().to_string()], |r| r.get(0)).map_err(io::Error::other)?;
                if !active {
                    return Err(io::Error::other("Shared workspace changed"));
                }
            }
            Ok(())
        };
        let mut tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(io::Error::other)?;
        check(&tx)?;
        if request["operation"] == "project_receipt_status" {
            let call = request["operation_id"].as_str()
                .filter(|id| !id.is_empty() && id.len() <= 512).ok_or_else(invalid)?;
            let saved: Option<(Vec<u8>, Option<String>)> = tx.query_row(
                "SELECT hash,result FROM project_receipts WHERE scope=? AND call=?",
                params![scope, call], |r| Ok((r.get(0)?,r.get(1)?)),
            ).optional().map_err(io::Error::other)?;
            let expected = request["digest"].as_str().ok_or_else(invalid)?;
            let Some((hash, result)) = saved else { return Ok(json!({"status":"unconfirmed"})); };
            use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
            if URL_SAFE_NO_PAD.encode(hash) != expected { return Err(invalid()); }
            return match result {
                Some(raw) => Ok(json!({"status":"recorded", "result":serde_json::from_str::<Value>(&raw)?})),
                None => Ok(json!({"status":"unconfirmed"})),
            };
        }
        let operation = if mutation {
            let call = request["operation_id"]
                .as_str()
                .filter(|id| !id.is_empty() && id.len() <= 512)
                .ok_or_else(invalid)?;
            let hash = project_call_hash(request)?;
            let saved: Option<(Vec<u8>, Option<String>)> = tx
                .query_row(
                    "SELECT hash,result FROM project_receipts WHERE scope=? AND call=?",
                    params![scope, call],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(io::Error::other)?;
            if let Some((previous, result)) = saved {
                if previous != hash.as_ref() {
                    return Err(invalid());
                }
                return match result {
                    Some(result) => Ok(serde_json::from_str(&result)?),
                    None => Ok(
                        json!({"success":false,"error_code":"remote_outcome_unknown","error":"上次操作的结果尚未确认，请先读取目标内容。"}),
                    ),
                };
            }
            tx.execute(
                "INSERT INTO project_receipts(scope,call,hash) VALUES(?,?,?)",
                params![scope, call, hash.as_ref()],
            )
            .map_err(io::Error::other)?;
            // A crash after the filesystem mutation must never re-run the same call.
            tx.commit().map_err(io::Error::other)?;
            tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(io::Error::other)?;
            check(&tx)?;
            Some(call)
        } else {
            None
        };
        let saved: Option<String> = tx
            .query_row(
                "SELECT version FROM project_read_versions WHERE scope=? AND topic=?",
                params![scope, topic],
                |r| r.get(0),
            )
            .optional()
            .map_err(io::Error::other)?;
        let (result, version) = apply(
            saved
                .map(|raw| serde_json::from_str(&raw))
                .transpose()?
                .unwrap_or_default(),
        )?;
        if result["success"] == true && version.is_object() {
            tx.execute("INSERT INTO project_read_versions VALUES(?,?,?) ON CONFLICT(scope,topic) DO UPDATE SET version=excluded.version", params![scope,topic,serde_json::to_string(&version)?]).map_err(io::Error::other)?;
        }
        if let Some(call) = operation {
            tx.execute(
                "UPDATE project_receipts SET result=? WHERE scope=? AND call=?",
                params![serde_json::to_string(&result)?, scope, call],
            )
            .map_err(io::Error::other)?;
        }
        tx.commit().map_err(io::Error::other)?;
        Ok(result)
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/project_receipts.rs"]
mod tests;
