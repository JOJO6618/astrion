//! A child checkpoint records the context immediately before consuming one parent instruction.

use std::{
    collections::HashSet,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{
    Parent, SubAgents, activity,
    communication::notice_queue,
    context_rows,
    execution::{matching, now, push_notice, storage, sync_instance},
    history_gate::ActorLease,
    owns_path,
    protocol::{NoticeType, message_id, notice, notice_id},
    registry::{Registry, checked_parent, sql, write_context},
    running, safe_id,
    scope::ChildScope,
    string, valid_task_id,
    worker::Context,
};

pub(super) fn is_work_id(id: &str) -> bool {
    id.len() <= 100
        && id
            .strip_prefix("child_work_")
            .is_some_and(|suffix| !suffix.is_empty())
        && safe_id(id)
}

pub(super) struct Checkpoint {
    work_id: String,
    message: String,
    created_at: f64,
    execution_root: String,
    message_count: usize,
    context: Value,
}

impl Checkpoint {
    pub(super) fn capture(
        context: &Context,
        id: &str,
        message: &str,
        execution_root: &str,
    ) -> Self {
        let header: serde_json::Map<_, _> = context
            .document
            .as_object()
            .expect("validated child context")
            .iter()
            .filter(|(key, _)| *key != "messages")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        Self {
            work_id: id.into(),
            message: message.into(),
            created_at: now(),
            execution_root: execution_root.into(),
            message_count: context.messages().len(),
            context: Value::Object(header),
        }
    }
}

pub(super) fn publish(
    db: &Connection,
    parent: &Parent,
    actor: &str,
    final_result: &Value,
    checkpoints: &[Checkpoint],
) -> io::Result<()> {
    if checkpoints.is_empty() {
        return Ok(());
    }
    let activity_offset = activity::complete_end(db, actor)?;
    let mut insert = db.prepare_cached(
        "INSERT INTO child_checkpoint(task_id,workspace_id,work_id,message,created_at,execution_root,message_count,
           context,output,final_result,activity_offset)
         VALUES(?,?,?,?,?,?,?,?,(SELECT output FROM child_task WHERE id=?),?,?)",
    ).map_err(sql)?;
    for entry in checkpoints {
        insert
            .execute(params![
                actor,
                parent.workspace_id,
                entry.work_id,
                entry.message,
                entry.created_at,
                entry.execution_root,
                entry.message_count,
                entry.context.to_string(),
                actor,
                final_result.as_str(),
                activity_offset
            ])
            .map_err(sql)?;
    }
    Ok(())
}

/// The parent may plan a file restore from these exact anchors. The generation
/// binds its final context commit to the same child state read during planning.
pub(crate) struct ChildRestore {
    pub(crate) actor_id: String,
    pub(crate) anchors: Vec<String>,
    seq: u64,
    generation: u64,
    lease: ActorLease,
}

impl SubAgents {
    /// Reserve an authenticated parent's idle child supervisor for a versioning transaction.
    pub(crate) fn reserve_idle_versioning(
        &self,
        parent: &Parent,
    ) -> Result<impl Drop + use<>, String> {
        let lease = self.reserve_versioning_recovery(parent)?;
        if !self.versioning_idle(parent)? {
            return Err("父对话尚有待处理的子智能体指令或汇报。".into());
        }
        Ok(lease)
    }

    /// Recovery can run after its own commit queued the withdrawal notice.
    pub(crate) fn reserve_versioning_recovery(
        &self,
        parent: &Parent,
    ) -> Result<impl Drop + use<>, String> {
        self.execution.actor_gate.reserve_parent(parent)
    }

    pub(crate) fn versioning_idle(&self, parent: &Parent) -> Result<bool, String> {
        if self.execution.actor_gate.parent_working(parent)? {
            return Ok(false);
        }
        let doc = self
            .registry
            .parent_document(&parent.conversation_id)
            .map_err(storage)?;
        let queued = matching(&doc, parent).values().any(|record| {
            string(record, "status") != Some("terminated")
                && record.get("work_paused") != Some(&Value::Bool(true))
                && record
                    .get("pending_work")
                    .and_then(Value::as_array)
                    .is_some_and(|queue| !queue.is_empty())
        });
        let notices =
            notice_queue(&doc, parent).is_some_and(|notices| notices.iter().any(Value::is_string));
        Ok(!queued && !notices && !self.execution.actor_gate.parent_working(parent)?)
    }

    /// Receives an already-authorized Parent. These methods do not acquire Runtime's Store.
    pub(crate) fn list_actors(&self, parent: &Parent) -> Result<Vec<Value>, String> {
        let records = self
            .registry
            .snapshot(&parent.conversation_id)
            .map_err(storage)?;
        let actors = records.get(&parent.conversation_id).into_iter().flat_map(|rows| rows.iter())
            .filter(|(id, row)| valid_task_id(id) && string(row, "task_id") == Some(id) && owns_path(row, &parent.root))
            .map(|(id, row)| {
                let status = if self.execution.actor_gate.working(parent, id) { "running" }
                    else if running(row) { "idle" } else { string(row, "status").unwrap_or("idle") };
                json!({"id":id,"actor_id":id,"name":string(row,"name").unwrap_or(id),"status":status})
            }).collect();
        Ok(actors)
    }

    pub(crate) fn list_child_checkpoints(
        &self,
        parent: &Parent,
        actor: &str,
    ) -> Result<Vec<Value>, String> {
        let mut db = self
            .registry
            .connect(false)
            .map_err(storage)?
            .ok_or("子智能体任务不存在。")?;
        let tx = db.transaction().map_err(storage)?;
        owned_record(&tx, parent, actor).map_err(storage)?;
        if !has_history(&tx).map_err(storage)? {
            return Ok(Vec::new());
        }
        let mut query = tx.prepare(
            "SELECT seq,work_id,message,created_at,execution_root,message_count FROM child_checkpoint
             WHERE task_id=? AND workspace_id=? ORDER BY seq DESC",
        ).map_err(storage)?;
        let rows = query.query_map(params![actor, parent.workspace_id], |row| {
            let seq: u64 = row.get(0)?;
            let work_id: String = row.get(1)?;
            let message: String = row.get(2)?;
            let created_at: f64 = row.get(3)?;
            let root: String = row.get(4)?;
            let count: usize = row.get(5)?;
            let nanos = (created_at * 1_000_000_000.0).round() as i128;
            let timestamp = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()
                .and_then(|stamp| stamp.format(&Rfc3339).ok());
            let preview = message.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect::<String>();
            Ok(json!({"seq":seq,"actor_id":actor,"actor_anchor":work_id,"rust_work_id":work_id,
                "boundary":"before","label":preview,"message_preview":preview,"message":message,
                "timestamp":timestamp,"created_at":created_at,"execution_root":root,"message_index":count}))
        }).map_err(storage)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(storage)
    }

    pub(crate) fn prepare_child_restore(
        &self,
        parent: &Parent,
        actor: &str,
        seq: u64,
    ) -> Result<ChildRestore, String> {
        let lease = self.execution.actor_gate.restore(parent, actor)?;
        let mut db = self
            .registry
            .connect(false)
            .map_err(storage)?
            .ok_or("子智能体任务不存在。")?;
        let tx = db.transaction().map_err(storage)?;
        owned_record(&tx, parent, actor).map_err(storage)?;
        load_checkpoint(&tx, parent, actor, seq).map_err(storage)?;
        let generation = generation(&tx, actor).map_err(storage)?;
        let mut query = tx.prepare(
            "SELECT work_id FROM child_checkpoint WHERE task_id=? AND workspace_id=? AND seq>=? ORDER BY seq",
        ).map_err(storage)?;
        let anchors = query
            .query_map(params![actor, parent.workspace_id, seq], |row| row.get(0))
            .map_err(storage)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(storage)?;
        Ok(ChildRestore {
            actor_id: actor.into(),
            anchors,
            seq,
            generation,
            lease,
        })
    }

    pub(crate) fn child_restore_applied(
        &self,
        parent: &Parent,
        actor: &str,
        transaction_id: &str,
    ) -> Result<bool, String> {
        check_transaction_id(transaction_id)?;
        let mut db = self
            .registry
            .connect(false)
            .map_err(storage)?
            .ok_or("子智能体历史存储不可用。")?;
        let tx = db.transaction().map_err(storage)?;
        owned_record(&tx, parent, actor).map_err(storage)?;
        if !has_history(&tx).map_err(storage)? {
            return Err("子智能体历史存储版本已变更。".into());
        }
        if committed(&tx, parent, actor, transaction_id)
            .map_err(storage)?
            .is_some()
        {
            return Ok(true);
        }
        let has_checkpoints: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM child_checkpoint WHERE task_id=? AND workspace_id=?)",
                params![actor, parent.workspace_id],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if !has_checkpoints {
            return Err("子智能体历史已变更，无法确认恢复事务。".into());
        }
        Ok(false)
    }

    pub(crate) fn restore_child_context(
        &self,
        parent: &Parent,
        plan: &ChildRestore,
        transaction_id: &str,
    ) -> Result<(), String> {
        check_transaction_id(transaction_id)?;
        let actor = plan.actor_id.as_str();
        if !self.execution.actor_gate.owns(&plan.lease, parent, actor) {
            return Err("子智能体恢复计划已失效。".into());
        }
        // The runtime Store is already locked. Never wait on a writer that
        // may itself need the Store, even for this same parent.
        let lock = self.registry.parent_lock(&parent.conversation_id).map_err(storage)?;
        let _registry = lock.try_lock().map_err(|_| storage("Child registry is busy; retry the restore"))?;
        let mut db = self
            .registry
            .connect(true)
            .map_err(storage)?
            .ok_or("子智能体历史存储不可用。")?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(storage)?;
        let mut record = owned_record(&tx, parent, actor).map_err(storage)?;
        if let Some(seq) = committed(&tx, parent, actor, transaction_id).map_err(storage)? {
            return if seq == plan.seq {
                Ok(())
            } else {
                Err("子智能体恢复事务标识已使用。".into())
            };
        }
        if generation(&tx, actor).map_err(storage)? != plan.generation {
            return Err("子智能体历史已变更，请重新预检。".into());
        }
        let target = load_checkpoint(&tx, parent, actor, plan.seq).map_err(storage)?;
        let current = context_rows::read(&tx, actor)
            .map_err(storage)?
            .ok_or("原子智能体上下文不存在。")?;
        let persisted_messages = current["messages"]
            .as_array()
            .ok_or("原子智能体上下文无效。")?
            .len();
        let mut context = Context {
            document: target.context,
            persisted_messages,
            rewrite_history: true,
            threshold: record["compress_threshold_tokens"]
                .as_u64()
                .unwrap_or(250_000),
            pending_answer_question: None,
        };
        let name = record["name"].as_str().unwrap_or(actor).to_owned();
        let status = if record["status"] == "terminated" {
            "terminated"
        } else {
            "idle"
        };
        let reason = if status == "terminated" {
            "terminated"
        } else {
            "restored"
        };
        retain_runtime_context(&mut context, &current, &record);
        context.set_status(status, reason);
        record["status"] = json!(status);
        record["end_reason"] = json!(reason);
        record["updated_at"] = json!(now());
        record["work_paused"] = json!(true);
        record["pending_work"] = json!([]);
        record["timeout_seconds"] = Value::Null;
        record["rust_current_work_id"] = json!(context.work_anchor());
        record["final_result"] = json!(target.final_result);
        let report_ids = retract_reports(&mut record, &plan.anchors);
        let state = tx
            .query_row(
                "SELECT state FROM child_state WHERE parent_id=?",
                [&parent.conversation_id],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(storage)?;
        let state = state
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(storage)?
            .unwrap_or(Value::Null);
        let mut document =
            json!({"tasks":{actor:record},"states":{(&parent.conversation_id):state}});
        sync_instance(&mut document, &parent.conversation_id, actor)?;
        let mut content =
            format!("[子智能体 {name} 的历史已恢复到所选指令之前。该指令及之后的先前汇报已撤回。]");
        if !report_ids.is_empty() {
            let mut ids = report_ids.iter().map(String::as_str).collect::<Vec<_>>();
            ids.sort_unstable();
            content.push_str(&format!("\n撤回的汇报 ID 为 {}。", ids.join("、")));
        }
        push_notice(
            &mut document,
            parent,
            notice(
                NoticeType::Output,
                &name,
                None,
                &message_id("msg"),
                &content,
            ),
        )?;
        let state = &mut document["states"][&parent.conversation_id];
        state["pending_master_messages"]
            .as_array_mut()
            .ok_or("子智能体消息队列无效。")?
            .retain(|notice| {
                !notice
                    .as_str()
                    .and_then(notice_id)
                    .is_some_and(|id| report_ids.contains(id))
            });
        let state = state.to_string();
        let record = &document["tasks"][actor];
        tx.execute(
            "UPDATE child_task SET record=?,output=?,activity_tail=0 WHERE id=?",
            params![record.to_string(), target.output, actor],
        )
        .map_err(storage)?;
        tx.execute("INSERT INTO child_state VALUES(?,?) ON CONFLICT(parent_id) DO UPDATE SET state=excluded.state",
            params![parent.conversation_id, state]).map_err(storage)?;
        rewind_activity(&tx, actor, target.activity_offset, &content).map_err(storage)?;
        tx.execute(
            "DELETE FROM child_checkpoint WHERE task_id=? AND workspace_id=? AND seq>=?",
            params![actor, parent.workspace_id, plan.seq],
        )
        .map_err(storage)?;
        write_context(&tx, &context).map_err(storage)?;
        tx.execute(
            "INSERT INTO child_restore_commit VALUES(?,?,?,?)",
            params![actor, parent.workspace_id, transaction_id, plan.seq],
        )
        .map_err(storage)?;
        tx.commit().map_err(storage)
    }
}

fn owned_record(db: &Connection, parent: &Parent, actor: &str) -> io::Result<Value> {
    if !valid_task_id(actor) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let raw = db
        .query_row(
            "SELECT record FROM child_task WHERE id=? AND parent_id=?",
            params![actor, parent.conversation_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(sql)?
        .ok_or(ErrorKind::NotFound)?;
    let record: Value = serde_json::from_str(&raw)?;
    if checked_parent(actor, &record).as_deref() != Some(&parent.conversation_id)
        || record
            .as_object()
            .is_none_or(|row| !owns_path(row, &parent.root))
    {
        return Err(ErrorKind::NotFound.into());
    }
    Ok(record)
}

fn check_transaction_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 100 || !safe_id(id) {
        return Err("无效的子智能体恢复事务标识。".into());
    }
    Ok(())
}

fn has_history(db: &Connection) -> io::Result<bool> {
    db.query_row("PRAGMA user_version", [], |row| row.get::<_, u64>(0))
        .map(|version| version >= 3)
        .map_err(sql)
}

fn generation(db: &Connection, actor: &str) -> io::Result<u64> {
    db.query_row(
        "SELECT history_generation FROM child_task WHERE id=?",
        [actor],
        |row| row.get(0),
    )
    .map_err(sql)
}

fn committed(
    db: &Connection,
    parent: &Parent,
    actor: &str,
    transaction_id: &str,
) -> io::Result<Option<u64>> {
    db.query_row("SELECT checkpoint_seq FROM child_restore_commit WHERE task_id=? AND workspace_id=? AND transaction_id=?",
        params![actor, parent.workspace_id, transaction_id], |row| row.get(0)).optional().map_err(sql)
}

struct StoredCheckpoint {
    context: Value,
    output: Option<String>,
    final_result: Option<String>,
    activity_offset: u64,
}

fn load_checkpoint(
    db: &Connection,
    parent: &Parent,
    actor: &str,
    seq: u64,
) -> io::Result<StoredCheckpoint> {
    if !has_history(db)? {
        return Err(ErrorKind::NotFound.into());
    }
    let (header, output, final_result, activity_offset, count) = db
        .query_row(
            "SELECT context,output,final_result,activity_offset,message_count FROM child_checkpoint
         WHERE task_id=? AND workspace_id=? AND seq=?",
            params![actor, parent.workspace_id, seq],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get::<_, usize>(4)?,
                ))
            },
        )
        .optional()
        .map_err(sql)?
        .ok_or(ErrorKind::NotFound)?;
    let mut context: Value = serde_json::from_str(&header)?;
    if context["task_id"] != actor || !context.is_object() {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut query = db
        .prepare_cached(
            "WITH preimages AS (
           SELECT message_seq,MIN(revision) AS revision FROM child_checkpoint_message
           WHERE task_id=?1 AND message_seq<?2 AND revision>=?3 GROUP BY message_seq
         )
         SELECT saved.message_seq,saved.body FROM child_checkpoint_message AS saved
         JOIN preimages USING(message_seq,revision) WHERE saved.task_id=?1
         UNION ALL
         SELECT live.seq,live.body FROM child_message AS live WHERE live.task_id=?1 AND live.seq<?2
         AND NOT EXISTS(SELECT 1 FROM preimages WHERE preimages.message_seq=live.seq) ORDER BY 1",
        )
        .map_err(sql)?;
    let mut rows = query.query(params![actor, count, seq]).map_err(sql)?;
    let mut messages = Vec::new();
    while let Some(row) = rows.next().map_err(sql)? {
        if row.get::<_, usize>(0).map_err(sql)? != messages.len() {
            return Err(ErrorKind::InvalidData.into());
        }
        messages.push(serde_json::from_str::<Value>(
            &row.get::<_, String>(1).map_err(sql)?,
        )?);
    }
    if messages.len() != count
        || messages
            .first()
            .is_none_or(|message| message["role"] != "system")
        || messages.iter().any(|message| !message.is_object())
    {
        return Err(ErrorKind::InvalidData.into());
    }
    context["messages"] = Value::Array(messages);
    Ok(StoredCheckpoint {
        context,
        output,
        final_result,
        activity_offset,
    })
}

pub(super) fn remember_report(record: &mut Value, anchor: Option<&str>, notice: &str) {
    let Some(anchor) = anchor else {
        return;
    };
    let reports = &mut record["rust_report_notices"][anchor];
    if reports.is_null() {
        *reports = json!([]);
    }
    if let Some(reports) = reports.as_array_mut() {
        reports.push(json!(notice));
    }
}

fn retract_reports(record: &mut Value, anchors: &[String]) -> HashSet<String> {
    let Some(reports) = record["rust_report_notices"].as_object_mut() else {
        return HashSet::new();
    };
    anchors
        .iter()
        .filter_map(|anchor| reports.remove(anchor))
        .filter_map(|notices| notices.as_array().cloned())
        .flatten()
        .filter_map(|notice| notice.as_str().map(str::to_owned))
        .collect()
}

fn retain_runtime_context(context: &mut Context, current: &Value, record: &Value) {
    // Keep the lifetime counters and the fixed execution binding. Restore only
    // the live context token estimate from the checkpoint.
    let tokens = context.document["stats"]["current_context_tokens"].clone();
    context.document["stats"] = current["stats"].clone();
    context.document["stats"]["current_context_tokens"] = tokens;
    context.document["round_id"] = record["round_id"].clone();
    context.document["working_dir"] = record["working_dir"].clone();
    context
        .document
        .as_object_mut()
        .expect("validated child context")
        .remove("external_session_id");
    let root = record["execution_root"]
        .as_str()
        .or_else(|| record["working_dir"].as_str());
    let prior = context.document["execution_root"]
        .as_str()
        .or_else(|| context.document["working_dir"].as_str());
    if let Some(root) = root
        && Some(root) != prior
    {
        let branch = record["rust_worktree"]["branch"]
            .as_str()
            .unwrap_or_default();
        let revision = record["worktree_revision"].as_u64().unwrap_or_default();
        context.append_worktree(Path::new(root), branch, revision, true);
    }
}

fn rewind_activity(db: &Connection, actor: &str, offset: u64, content: &str) -> io::Result<()> {
    let high_water = activity::complete_end(db, actor)?;
    if offset > high_water {
        return Err(ErrorKind::InvalidData.into());
    }
    db.execute(
        "DELETE FROM child_activity WHERE task_id=? AND end_offset>?",
        params![actor, offset],
    )
    .map_err(sql)?;
    // Do not recycle old byte offsets. Readers with a discarded cursor get a reset.
    let event = json!({"type":"progress","subtype":"history_restored","content":content,"ts":(now()*1000.0) as u64}).to_string();
    let end = high_water
        .checked_add(event.len() as u64 + 1)
        .ok_or(ErrorKind::InvalidData)?;
    activity::insert(db, actor, offset, end, Some(&event))
}

/// Read a fixed child's trusted execution scope without reacquiring the Runtime Store.
pub(crate) fn versioning_child_scope(
    data: &Path,
    parent: &Parent,
    actor: &str,
) -> Result<(PathBuf, String, PathBuf), String> {
    let db = Registry::new(data.to_owned())
        .connect(false)
        .map_err(storage)?
        .ok_or("子智能体任务不存在。")?;
    let record = owned_record(&db, parent, actor).map_err(storage)?;
    let fields = record.as_object().ok_or("无效的子智能体状态。")?;
    let scope = ChildScope::bind(fields, &parent.workspace_id, &parent.root, data)?;
    let access = string(fields, "access_level").ok_or("子智能体固定权限不可用。")?;
    Ok((
        scope.execution_root().to_owned(),
        access.into(),
        scope.working_dir().to_owned(),
    ))
}

#[cfg(test)]
#[path = "../../../test/2026-11-30_子智能体版本控制/child_history.rs"]
mod tests;
