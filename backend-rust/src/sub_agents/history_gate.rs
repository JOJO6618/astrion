//! Serializes restore with dispatch independently of the child supervisor lock.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use super::Parent;

#[derive(Default)]
pub(super) struct ActorGate(Arc<Mutex<GateState>>);

#[derive(Default)]
struct GateState {
    parents: HashSet<ParentKey>,
    actors: HashMap<ActorKey, State>,
}

#[derive(Clone, Copy)]
enum State {
    Working(usize),
    Restoring,
}

#[derive(Clone, Hash, Eq, PartialEq)]
struct ParentKey(String, String);

impl From<&Parent> for ParentKey {
    fn from(parent: &Parent) -> Self {
        Self(parent.workspace_id.clone(), parent.conversation_id.clone())
    }
}

#[derive(Hash, Eq, PartialEq)]
struct ActorKey(ParentKey, String);

pub(super) struct ActorLease {
    gate: Arc<Mutex<GateState>>,
    key: ActorKey,
}

pub(super) struct ParentLease {
    gate: Arc<Mutex<GateState>>,
    key: ParentKey,
}

impl ActorGate {
    pub(super) fn work(&self, parent: &Parent, actor: &str) -> Result<ActorLease, String> {
        let key = ActorKey(parent.into(), actor.into());
        let mut gate = self.0.lock().map_err(|_| "子智能体恢复状态不可用。")?;
        if gate.parents.contains(&key.0) {
            return Err("父对话正在恢复历史。".into());
        }
        match gate
            .actors
            .entry(ActorKey(key.0.clone(), key.1.clone()))
            .or_insert(State::Working(0))
        {
            State::Restoring => return Err("子智能体正在恢复历史。".into()),
            State::Working(count) => *count += 1,
        }
        Ok(ActorLease {
            gate: self.0.clone(),
            key,
        })
    }

    pub(super) fn restore(&self, parent: &Parent, actor: &str) -> Result<ActorLease, String> {
        let key = ActorKey(parent.into(), actor.into());
        let mut gate = self.0.lock().map_err(|_| "子智能体恢复状态不可用。")?;
        if let Some(state) = gate.actors.get(&key) {
            return Err(match state {
                State::Working(_) => "子智能体还在运行，无法撤回。",
                State::Restoring => "子智能体正在恢复历史。",
            }
            .into());
        }
        gate.actors
            .insert(ActorKey(key.0.clone(), key.1.clone()), State::Restoring);
        Ok(ActorLease {
            gate: self.0.clone(),
            key,
        })
    }

    pub(super) fn reserve_parent(&self, parent: &Parent) -> Result<ParentLease, String> {
        let key = ParentKey::from(parent);
        let mut gate = self.0.lock().map_err(|_| "子智能体恢复状态不可用。")?;
        if gate.parents.contains(&key) || gate.actors.keys().any(|actor| actor.0 == key) {
            return Err("父对话的子智能体正在运行或恢复历史。".into());
        }
        gate.parents.insert(key.clone());
        Ok(ParentLease {
            gate: self.0.clone(),
            key,
        })
    }

    pub(super) fn parent_working(&self, parent: &Parent) -> Result<bool, String> {
        let key = ParentKey::from(parent);
        let gate = self.0.lock().map_err(|_| "子智能体恢复状态不可用。")?;
        Ok(gate
            .actors
            .iter()
            .any(|(id, state)| id.0 == key && matches!(state, State::Working(_))))
    }

    /// Child task IDs are database-wide primary keys. Worktree occupancy must
    /// include other parents without taking a second parent's business lock.
    pub(super) fn working_actors(&self) -> Result<HashSet<String>, String> {
        let gate = self.0.lock().map_err(|_| "子智能体恢复状态不可用。")?;
        Ok(gate.actors.iter().filter_map(|(key, state)| {
            matches!(state, State::Working(_)).then(|| key.1.clone())
        }).collect())
    }

    pub(super) fn working(&self, parent: &Parent, actor: &str) -> bool {
        let key = ActorKey(parent.into(), actor.into());
        self.0
            .lock()
            .is_ok_and(|gate| matches!(gate.actors.get(&key), Some(State::Working(_))))
    }

    pub(super) fn owns(&self, lease: &ActorLease, parent: &Parent, actor: &str) -> bool {
        Arc::ptr_eq(&self.0, &lease.gate)
            && lease.key.0 == ParentKey::from(parent)
            && lease.key.1 == actor
    }
}

impl Drop for ActorLease {
    fn drop(&mut self) {
        if let Ok(mut gate) = self.gate.lock() {
            match gate.actors.get_mut(&self.key) {
                Some(State::Working(count)) if *count > 1 => *count -= 1,
                _ => {
                    gate.actors.remove(&self.key);
                }
            }
        }
    }
}

impl Drop for ParentLease {
    fn drop(&mut self) {
        if let Ok(mut gate) = self.gate.lock() {
            gate.parents.remove(&self.key);
        }
    }
}
