//! Resolve Asta's scheduled child by the persistent plan identity. Keep old
//! instances available for follow-up, even when the next run gets a new one.
use super::{Parent, SubAgents, execution::storage, running, scope::ChildScope, worker::Context};
use serde_json::Value;
use std::io::ErrorKind;

pub(crate) const PLAN_CHILD_BUSY: &str = "The plan child is still running";

impl SubAgents {
    pub(crate) fn plan_child(
        &self,
        parent: &Parent,
        plan_id: &str,
        run_id: &str,
        settings: &Value,
    ) -> Result<Option<String>, String> {
        let state = self.parent_state(&parent.conversation_id)?;
        let live = state.lock()?;
        let doc = self
            .registry
            .parent_document(&parent.conversation_id)
            .map_err(storage)?;
        // Only legacy plans lack a binding. A missing bound child must never
        // silently reactivate an older instance with stale context.
        let bound = doc["states"][&parent.conversation_id]["plan_children"][plan_id].as_str();
        let candidate = doc["tasks"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(id, _)| bound.is_none_or(|target| target == id.as_str()))
            .filter(|(_, row)| {
                row["asta_owner"] == true
                    && row["conversation_id"] == parent.conversation_id
                    && row["asta_schedule"]["schedule_id"] == plan_id
            })
            .max_by_key(|(_, row)| {
                (
                    row["asta_schedule"]["run_id"] == run_id,
                    row["agent_id"].as_u64(),
                )
            });
        let Some((id, row)) = candidate else {
            return Ok(None);
        };
        let name = row["name"].as_str().ok_or("Missing scheduled child name")?;
        // A crash between dispatch and saving the running receipt must never
        // submit the same occurrence twice, even under the `new` policy.
        if row["asta_schedule"]["run_id"] == run_id {
            return Ok(Some(name.to_owned()));
        }
        if settings["reuse_policy"] == "new"
            || row["status"] == "terminated"
            || row["rust_workspace_id"] != parent.workspace_id
            || row["access_level"] != settings["access_level"]
            || row["browser_enabled"] != settings["browser_enabled"]
        {
            return Ok(None);
        }
        let record = row.as_object().ok_or("Invalid scheduled child")?;
        if live.workers.contains_key(id) || running(record) {
            return Err(PLAN_CHILD_BUSY.into());
        }
        // Check local model resolution only. In-flight request failures never
        // cause an occurrence to be dispatched again on another instance.
        if self.model(&live, id, row).is_err() {
            return Ok(None);
        }
        if ChildScope::bind(
            record,
            &parent.workspace_id,
            &parent.root,
            self.registry.data_dir(),
        )
        .is_err()
        {
            return Ok(None);
        }
        match self.registry.context(id) {
            Ok(Some(context)) if Context::valid(&context) => Ok(Some(name.to_owned())),
            Ok(_) => Ok(None),
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::InvalidData | ErrorKind::UnexpectedEof
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(storage(error)),
        }
    }

    /// Observation can race an ordinary follow-up on this same idle instance.
    pub(crate) fn plan_status(&self, parent: &Parent, name: &str) -> Result<Value, String> {
        use super::execution::{find_name, matching};
        let state = self.parent_state(&parent.conversation_id)?;
        let _live = state.lock()?;
        let doc = self
            .registry
            .parent_document(&parent.conversation_id)
            .map_err(storage)?;
        let records = matching(&doc, parent);
        let Some(id) = find_name(&records, name) else {
            return Ok(Value::Null);
        };
        let row = &records[id];
        let Some(schedule) = row.get("asta_schedule") else {
            return Ok(Value::Null);
        };
        let result = &schedule["result"];
        if result.is_object() {
            return Ok(
                serde_json::json!({"schedule_run_id":row["asta_schedule"]["run_id"],
                "end_reason":result["end_reason"],"final_result":result["final_result"]}),
            );
        }
        Ok(super::protocol::public_record(row))
    }
}
