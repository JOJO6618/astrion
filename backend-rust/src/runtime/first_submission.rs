use super::*;
use ring::digest::{Context, SHA256};
use std::collections::HashMap;
use std::sync::{LazyLock, Weak};

/// Serialize only requests for the same first message, before worktree preparation.
type Gates = HashMap<(String, Uuid), Weak<Mutex<()>>>;
static GATES: LazyLock<Mutex<Gates>> = LazyLock::new(Mutex::default);

pub struct FirstSubmission {
    pub(crate) id: Uuid,
    pub(crate) fingerprint: String,
}

impl FirstSubmission {
    pub fn from_request(
        body: &Value,
        principal: &ApprovalPrincipal,
    ) -> Result<Option<Self>, RuntimeError> {
        let Some(key) = body.get("first_submission_id") else {
            return Ok(None);
        };
        if !body["conversation_settings"].is_object() || !body["conversation_id"].is_null() {
            return Err(RuntimeError::bad_request(
                "First submission requires new conversation settings",
            ));
        }
        let id = key
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| RuntimeError::bad_request("Invalid first submission ID"))?;
        let mut hash = Context::new(&SHA256);
        hash.update(principal.username().as_bytes());
        hash.update(&[0]);
        hash.update(&serde_json::to_vec(body).map_err(RuntimeError::storage)?);
        let fingerprint = hash
            .finish()
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Ok(Some(Self { id, fingerprint }))
    }

    pub fn gate(&self, workspace: &str) -> Arc<Mutex<()>> {
        let mut gates = GATES.lock().unwrap_or_else(|e| e.into_inner());
        gates.retain(|_, gate| gate.strong_count() > 0);
        let entry = gates.entry((workspace.to_owned(), self.id)).or_default();
        entry.upgrade().unwrap_or_else(|| {
            let gate = Arc::new(Mutex::new(()));
            *entry = Arc::downgrade(&gate);
            gate
        })
    }
}

impl Runtime {
    pub fn accepted_first_submission(
        &self,
        ws: &RegisteredWorkspace,
        request: &FirstSubmission,
    ) -> Result<Option<Value>, RuntimeError> {
        let store = self.store()?;
        verify_workspace_binding(&store, &ws.id, Some(&ws.path))?;
        let dir = store.workspace_dir(&ws.id)?;
        if !dir.join(crate::conversation_db::FILENAME).exists() {
            return Ok(None);
        }
        let db = crate::conversation_db::Database::open(&dir).map_err(RuntimeError::storage)?;
        let Some((fingerprint, id, task)) = db
            .first_submission(&request.id.to_string())
            .map_err(RuntimeError::storage)?
        else {
            return Ok(None);
        };
        if fingerprint != request.fingerprint {
            return Err(RuntimeError::new(
                409,
                "First submission ID already used for different input",
            ));
        }
        // Replay from the authoritative display snapshot, including after a backend restart.
        Ok(Some(
            json!({"success":true,"data":{"conversation_id":id,"task_id":task,"workspace_id":ws.id,"replayed":true}}),
        ))
    }
}
