use std::{collections::HashSet, io, path::Path};

use cap_std::fs::Dir;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{
    CONVERSATION_ONLY, INPUTS, RuntimeError, Store, WORKSPACE_AND_CONVERSATION, actor_restore,
    checkpoint_missing, files,
    integration::{execution_root, require_idle, timestamp},
    open_data_directory, python_bool, sequence, shallow, shallow_write, storage,
    transaction::{self, RestoreError, Scope, Transaction},
    verify_record_owner,
};
use crate::{
    conversation_db::{Database, checkpoint_versions::MessageRevision},
    legacy::{LegacyDocument, LegacyKind},
    runtime::{legacy_error, store::Task},
};

const META: &str = "meta.json";
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

pub(super) struct Directories {
    pub records: Dir,
    pub session: Dir,
}

impl Directories {
    pub fn open(store: &Store, workspace: &str, id: &str) -> Result<Self, RuntimeError> {
        store.conversation_path(workspace, id)?;
        let data = open_data_directory(&store.data_dir).map_err(storage)?;
        verify_record_owner(store, &data, workspace, id)?;
        let records = files::child(&data, "save", true)
            .map_err(storage)?
            .expect("save created");
        let session = files::child(&records, id, true)
            .map_err(storage)?
            .expect("session records created");
        Ok(Self { records, session })
    }
}

pub(super) fn configure(
    store: &Store,
    workspace: &str,
    id: &str,
    enabled: bool,
    initial_document: Option<&Value>,
) -> Result<Value, RuntimeError> {
    let (header, _) = store.header(workspace, id)?;
    let document = LegacyDocument::from_value(header).map_err(legacy_error)?;
    if document.kind() != LegacyKind::Agent {
        return Err(RuntimeError::session_not_found());
    }
    let record = Directories::open(store, workspace, id)?;
    let _lock = files::lock(&record.session).map_err(storage)?;
    let current = document.raw();
    let config = &current["metadata"]["versioning"];
    let root = execution_root(store, workspace, current)?;
    let mut rows = rows(&record.session)?;
    let mut previous_meta = meta(&record.session)?;
    let mut initial = None;
    if enabled && !rows.iter().any(|row| sequence(row) == 0) {
        let label = if crate::web_assets::personalization::english(&store.data_dir) {
            "Initial State"
        } else {
            "初始状态"
        };
        let mut row = checkpoint_row(
            0,
            label,
            -1,
            "initial",
            &root,
            CONVERSATION_ONLY,
            EMPTY_TREE,
            None,
        );
        row["snapshot_file"] = json!("snapshots/0.json");
        row["rust_snapshot_version"] = json!(1);
        rows.push(row);
        let mut baseline = snapshot(
            store,
            workspace,
            initial_document.unwrap_or(current),
            -1,
            "initial",
            None,
        )?;
        if initial_document.is_some() {
            // The revision refers to the atomic first-message commit, but checkpoint
            // zero restores the empty prefix and the metadata from before admission.
            baseline["rust_message_revision"]["count"] = json!(0);
        }
        initial = Some(baseline);
    }
    let (seq, tree) = latest(&rows);
    let timestamp = timestamp();
    let versioning = next_config(config, enabled, CONVERSATION_ONLY, seq, &tree, &timestamp);
    set_meta(&mut previous_meta, &versioning, &tree);
    let mut tx = Transaction::for_versioning(
        &record.session,
        &record.records,
        workspace,
        id,
        config,
        &versioning,
    )?;
    if let Some(initial) = initial {
        put_json(&mut tx, id, "snapshots/0.json", &initial)?;
        put_rows(&mut tx, id, &rows)?;
    }
    put_json(&mut tx, id, META, &previous_meta)?;
    tx.commit_versioning(store, versioning)?;
    Ok(
        json!({"conversation_id":id,"enabled":enabled,"mode":"overwrite",
        "tracking_mode":CONVERSATION_ONLY,"last_commit":tree,"last_input_seq":seq}),
    )
}

pub(super) fn checkpoint(
    store: &Store,
    task: &Task,
    current: &Value,
    before: &Value,
    root: &Path,
    prior_count: usize,
    anchor: &str,
    message: &str,
) -> Result<(), RuntimeError> {
    let id = &task.conversation_id;
    let workspace = &task.workspace_id;
    let record = Directories::open(store, workspace, id)?;
    let _lock = files::lock(&record.session).map_err(storage)?;
    let mut rows = rows(&record.session)?;
    if rows.iter().any(|row| row["rust_task_id"] == task.start.id && row["actor_anchor"] == anchor) {
        return Ok(());
    }
    let mut previous_meta = meta(&record.session)?;
    let config = &current["metadata"]["versioning"];
    let (last, _) = latest(&rows);
    let seq = last
        .max(config["last_input_seq"].as_u64().unwrap_or(0))
        .max(previous_meta["last_input_seq"].as_u64().unwrap_or(0))
        .checked_add(1)
        .ok_or_else(|| storage(io::Error::other("Checkpoint sequence exhausted")))?;
    let timestamp = timestamp();
    let index = prior_count as i64;
    let mut row = checkpoint_row(
        seq,
        message,
        index,
        "running",
        root,
        CONVERSATION_ONLY,
        EMPTY_TREE,
        Some(EMPTY_TREE),
    );
    let tree = row["tree_hash"].clone();
    row["snapshot_file"] = json!(format!("snapshots/{seq}.json"));
    row["rust_snapshot_version"] = json!(1);
    row["rust_task_id"] = json!(task.start.id);
    row["actor_anchor"] = json!(anchor);
    row["boundary"] = json!("before");
    rows.push(row);
    let versioning = next_config(config, true, CONVERSATION_ONLY, seq, &tree, &timestamp);
    set_meta(&mut previous_meta, &versioning, &tree);
    let mut tx = Transaction::for_versioning(
        &record.session,
        &record.records,
        workspace,
        id,
        config,
        &versioning,
    )?;
    // Admission only appends messages. The saved revision still refers to the old prefix.
    let mut state = snapshot(store, workspace, before, index, "running", None)?;
    state["rust_message_revision"]["count"] = json!(prior_count);
    put_json(&mut tx, id, &format!("snapshots/{seq}.json"), &state)?;
    put_rows(&mut tx, id, &rows)?;
    put_json(&mut tx, id, META, &previous_meta)?;
    tx.commit_versioning(store, versioning)
}

pub(super) fn has_before_checkpoint(session: &Dir, anchor: &str) -> Result<bool, RuntimeError> {
    if transaction::pending(session)?.is_some() {
        return Ok(false);
    }
    Ok(rows(session)?.iter().any(|row| row["boundary"] == "before" && row["actor_anchor"] == anchor))
}

pub(super) fn latest_before_anchor(store: &Store, task: &Task) -> Result<Option<String>, RuntimeError> {
    let data = open_data_directory(&store.data_dir).map_err(storage)?;
    let Some(records) = files::child(&data, "save", false).map_err(storage)? else {
        return Ok(None);
    };
    let Some(session) = files::child(&records, &task.conversation_id, false).map_err(storage)? else {
        return Ok(None);
    };
    verify_record_owner(store, &data, &task.workspace_id, &task.conversation_id)?;
    if transaction::pending(&session)?.is_some() {
        return Err(RuntimeError::new(409, "Versioning recovery is pending"));
    }
    Ok(rows(&session)?.into_iter().filter(|row| row["boundary"] == "before" && row["actor_anchor"].is_string())
        .max_by_key(sequence).and_then(|row| row["actor_anchor"].as_str().map(str::to_owned)))
}

pub(super) fn finish_checkpoint(
    store: &Store,
    task: &Task,
    status: &str,
) -> Result<(), RuntimeError> {
    let data = open_data_directory(&store.data_dir).map_err(storage)?;
    let Some(records) = files::child(&data, "save", false).map_err(storage)? else {
        return Ok(());
    };
    let Some(session) = files::child(&records, &task.conversation_id, false).map_err(storage)?
    else {
        return Ok(());
    };
    verify_record_owner(store, &data, &task.workspace_id, &task.conversation_id)?;
    let _lock = files::lock(&session).map_err(storage)?;
    if transaction::pending(&session)?.is_some() {
        return Ok(());
    }
    let mut rows = rows(&session)?;
    let mut changed = false;
    for row in &mut rows {
        if row["boundary"] == "before" && row["rust_task_id"] == task.start.id && row["run_status"] != status {
            row["run_status"] = json!(status);
            changed = true;
        }
    }
    if changed {
        files::write_rows(&session, INPUTS, &rows).map_err(storage)?;
    }
    Ok(())
}

pub(super) fn restore(
    store: &Store,
    workspace: &str,
    id: &str,
    body: &Value,
) -> Result<Value, RestoreError> {
    let document = agent(store, workspace, id)?;
    let current = document.raw();
    let config = &current["metadata"]["versioning"];
    if !python_bool(&config["enabled"]) {
        return Err(RuntimeError::bad_request("Versioning is not enabled").into());
    }
    let seq = if body["seq"].is_null() {
        0
    } else {
        as_u64(&body["seq"])
            .ok_or_else(|| RuntimeError::bad_request("Invalid checkpoint sequence"))?
    };
    let copy = body["mode"]
        .as_str()
        .is_some_and(|mode| mode.eq_ignore_ascii_case("copy"));
    let record = Directories::open(store, workspace, id)?;
    let _lock = files::lock(&record.session).map_err(storage)?;
    let rows = rows(&record.session)?;
    let row = rows
        .iter()
        .rev()
        .find(|row| sequence(row) == seq)
        .ok_or_else(checkpoint_missing)?;
    let mut snapshot = load_snapshot(&record.session, row)?;
    let shallow_id = legacy_anchor(row, snapshot.as_ref());
    let explicit_scope = body.get("tracking_mode").map(restore_scope).transpose()?;
    let legacy = row["boundary"] != "before";
    if shallow_id.is_none() && super::legacy_deep_candidate(row, super::legacy_deep_scope(config)) {
        return Err(
            RuntimeError::bad_request("Legacy deep backup checkpoints cannot be restored").into(),
        );
    }
    let with_files = explicit_scope.unwrap_or(shallow_id.is_some());
    if with_files && legacy && shallow_id.is_none() && config["backup_mode"] == "full" {
        return Err(RuntimeError::bad_request(
            "Restoring files from a legacy deep backup is unsupported",
        )
        .into());
    }
    let workspace_root = &store.workspaces[workspace];
    let legacy_root = if with_files && shallow_id.is_some() {
        let root = execution_root(store, workspace, current)?;
        verify_origin(row, &root, workspace_root)?;
        Some(root)
    } else {
        None
    };
    let legacy_file_id = legacy_root.as_ref().and(shallow_id).map(str::to_owned);
    if with_files {
        require_idle(store, workspace, None)?;
    }
    if let Some(snapshot) = &mut snapshot {
        materialize_messages(store, workspace, snapshot)?;
    }
    let target_id = if copy {
        format!("conv_{}", Uuid::new_v4().simple())
    } else {
        id.to_owned()
    };
    let timestamp = timestamp();
    let tracking = if with_files {
        WORKSPACE_AND_CONVERSATION
    } else {
        CONVERSATION_ONLY
    };
    let tree = row
        .get("tree_hash")
        .filter(|value| value.is_string())
        .cloned()
        .unwrap_or_else(|| json!(EMPTY_TREE));
    let keep = |candidate: &Value| {
        let candidate_seq = sequence(candidate);
        candidate_seq < seq || (legacy && candidate_seq == seq)
    };
    let kept: Vec<_> = rows
        .iter()
        .filter(|candidate| keep(candidate))
        .cloned()
        .collect();
    let (last_seq, last_tree) = latest_restorable(&record.session, &kept, config)?;
    let versioning = next_config(config, true, tracking, last_seq, &last_tree, &timestamp);
    let mut previous_meta = meta(&record.session)?;
    set_meta(&mut previous_meta, &versioning, &last_tree);
    previous_meta["last_restored_tree_hash"] = tree;
    let next = restored_document(
        current,
        snapshot.as_ref(),
        row,
        &target_id,
        &timestamp,
        versioning,
        copy,
    )?;
    let mut tx = Transaction::new(
        &record.session,
        &record.records,
        workspace,
        id,
        legacy_root.as_deref(),
        (!copy).then_some(current),
        &next,
    )?;
    if with_files {
        tx.enable_report(workspace_root).map_err(storage)?;
    }
    let mut anchors = HashSet::new();
    for checkpoint in rows.iter().filter(|row| sequence(row) > seq).chain([row]) {
        if checkpoint["boundary"] == "before" {
            let anchor = checkpoint["actor_anchor"]
                .as_str()
                .filter(|anchor| !anchor.is_empty())
                .ok_or_else(|| {
                    RuntimeError::storage("Before checkpoint has no instruction anchor")
                })?;
            anchors.insert(anchor.to_owned());
        }
    }
    let shallow = shallow::History::open(&record.session).map_err(storage)?;
    if let (Some(shallow_id), Some(root)) = (legacy_file_id.as_deref(), legacy_root.as_deref()) {
        let history = shallow
            .as_ref()
            .ok_or_else(|| storage(io::Error::other("Missing shallow backup history")))?;
        let snapshot = history
            .snapshots
            .iter()
            .find(|state| state.message_id == shallow_id)
            .ok_or_else(|| storage(io::Error::other("Shallow checkpoint state is missing")))?;
        let paths = snapshot
            .tracked_file_backups
            .keys()
            .map(|path| shallow_write::relative_path(root, &store.data_dir, path))
            .collect::<io::Result<HashSet<_>>>()
            .map_err(storage)?;
        actor_restore::guard_legacy(store, &record.session, workspace, id, root, &paths, &mut tx)?;
        shallow_write::restore(history, root, &store.data_dir, shallow_id, &mut tx)
            .map_err(storage)?;
    }
    actor_restore::stage(
        store,
        &record.session,
        &mut tx,
        workspace,
        id,
        &target_id,
        "main",
        &anchors,
        with_files,
    )?;
    if let Some(history) = shallow.as_ref() {
        let mut retained = Vec::new();
        for row in &kept {
            let snapshot = load_snapshot(&record.session, row)?;
            if let Some(message_id) = legacy_anchor(row, snapshot.as_ref()) {
                retained.push(message_id.to_owned());
            }
        }
        shallow_write::save_branch(history, &target_id, &retained, copy, &mut tx)
            .map_err(storage)?;
    }
    for row in &rows {
        let Some(name) = snapshot_name(row)? else {
            continue;
        };
        let path = format!("{target_id}/snapshots/{name}");
        if copy && keep(row) {
            if let Some(state) = read_snapshot_bytes(&record.session, &name)? {
                tx.put(&path, state).map_err(storage)?;
            }
        } else if !copy && !keep(row) {
            tx.change(Scope::Records, &path, None).map_err(storage)?;
        }
    }
    put_rows(&mut tx, &target_id, &kept)?;
    put_json(&mut tx, &target_id, META, &previous_meta)?;
    let report = tx.commit(store, next)?;
    Ok(json!({
        "actor_id":"main","restore_mode":if copy {"copy"} else {"overwrite"},"conversation_id":target_id,
        "restored_seq":seq,"restored_commit":row.get("tree_hash"),"tracking_mode":tracking,
        "source_conversation_id":id,"report_path":report.report_path,"files":report.files,
    }))
}

fn restore_scope(scope: &Value) -> Result<bool, RuntimeError> {
    match scope.as_str().map(str::trim) {
        Some(mode) if mode.eq_ignore_ascii_case(CONVERSATION_ONLY) => Ok(false),
        Some(mode) if mode.eq_ignore_ascii_case(WORKSPACE_AND_CONVERSATION) => Ok(true),
        _ => Err(RuntimeError::bad_request("Invalid restore tracking mode")),
    }
}

fn legacy_anchor<'a>(row: &'a Value, snapshot: Option<&'a Value>) -> Option<&'a str> {
    if row["boundary"] == "before" {
        return None;
    }
    super::message_id(row).or_else(|| snapshot.and_then(super::message_id))
}

fn agent(store: &Store, workspace: &str, id: &str) -> Result<LegacyDocument, RuntimeError> {
    let document = store.read(workspace, id)?;
    if document.kind() != LegacyKind::Agent {
        return Err(RuntimeError::session_not_found());
    }
    Ok(document)
}

fn verify_origin(row: &Value, actual: &Path, workspace: &Path) -> Result<(), RuntimeError> {
    let expected = row["execution_root"]
        .as_str()
        .or_else(|| row["workspace_path"].as_str())
        .filter(|path| !path.is_empty())
        .map(Path::new);
    if expected.unwrap_or(workspace) != actual {
        return Err(RuntimeError::new(
            409,
            "Checkpoint belongs to a different execution root",
        ));
    }
    Ok(())
}

fn rows(record: &Dir) -> Result<Vec<Value>, RuntimeError> {
    files::rows::<Map<String, Value>>(record, INPUTS)
        .map(|rows| rows.into_iter().map(Value::Object).collect())
        .map_err(storage)
}

fn meta(record: &Dir) -> Result<Value, RuntimeError> {
    Ok(files::read_json::<Map<String, Value>>(record, META)
        .map_err(storage)?
        .map(Value::Object)
        .unwrap_or_else(|| json!({})))
}

fn latest(rows: &[Value]) -> (u64, Value) {
    rows.iter()
        .max_by_key(|row| sequence(row))
        .map_or((0, Value::Null), |row| {
            (sequence(row), row["tree_hash"].clone())
        })
}

fn latest_restorable(
    session: &Dir,
    rows: &[Value],
    config: &Value,
) -> Result<(u64, Value), RuntimeError> {
    let mut latest = None;
    for row in rows {
        if super::legacy_deep_candidate(row, super::legacy_deep_scope(config))
            && super::message_id(row).is_none()
            && legacy_anchor(row, load_snapshot(session, row)?.as_ref()).is_none()
        {
            continue;
        }
        if latest.is_none_or(|current| sequence(current) <= sequence(row)) {
            latest = Some(row);
        }
    }
    Ok(latest.map_or((0, Value::Null), |row| {
        (sequence(row), row["tree_hash"].clone())
    }))
}

fn next_config(
    config: &Value,
    enabled: bool,
    tracking: &str,
    seq: u64,
    tree: &Value,
    time: &str,
) -> Value {
    let mut config = config.as_object().cloned().unwrap_or_default();
    config.remove("backup_mode");
    config.extend([
        ("enabled".into(), json!(enabled)),
        ("mode".into(), json!("overwrite")),
        ("tracking_mode".into(), json!(tracking)),
        ("last_input_seq".into(), json!(seq)),
        ("last_commit".into(), tree.clone()),
        ("updated_at".into(), json!(time)),
    ]);
    Value::Object(config)
}

fn set_meta(meta: &mut Value, config: &Value, tree: &Value) {
    for key in [
        "enabled",
        "mode",
        "tracking_mode",
        "last_input_seq",
        "updated_at",
    ] {
        meta[key] = config[key].clone();
    }
    meta["last_tree_hash"] = tree.clone();
}

fn checkpoint_row(
    seq: u64,
    message: &str,
    index: i64,
    run_status: &str,
    root: &Path,
    tracking: &str,
    tree: &str,
    parent: Option<&str>,
) -> Value {
    let message = message.trim();
    let preview: String = message
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect();
    json!({"seq":seq,"message":message,"message_preview":preview,"message_index":index,
        "timestamp":timestamp(),"workspace_path":root,"execution_root":root,
        "tree_hash":tree,"parent_tree_hash":parent,"insertions":0,"deletions":0,
        "files_changed":0,"files":[],"changed":false,"run_status":run_status,"tracking_mode":tracking})
}

pub(super) fn database(store: &Store, workspace: &str, id: &str) -> Result<Database, RuntimeError> {
    let path = store.conversation_path(workspace, id)?;
    let dir = path.parent().expect("conversation path has a parent");
    if !dir.join(crate::conversation_db::FILENAME).is_file() {
        return Err(RuntimeError::session_not_found());
    }
    Database::open(dir).map_err(RuntimeError::storage)
}

fn snapshot(
    store: &Store,
    workspace: &str,
    document: &Value,
    index: i64,
    status: &str,
    shallow_id: Option<&str>,
) -> Result<Value, RuntimeError> {
    let id = document["id"]
        .as_str()
        .ok_or_else(RuntimeError::session_not_found)?;
    let messages = database(store, workspace, id)?
        .capture_checkpoint(workspace, id)
        .map_err(RuntimeError::storage)?;
    Ok(
        json!({"conversation_id":document["id"],"title":document["title"],"metadata":document["metadata"],
        "rust_message_revision":messages,"message_index":index,"run_status":status,"shallow_message_id":shallow_id}),
    )
}

fn materialize_messages(
    store: &Store,
    workspace: &str,
    snapshot: &mut Value,
) -> Result<(), RuntimeError> {
    if let Some(revision) = snapshot.get("rust_message_revision") {
        let reference: MessageRevision =
            serde_json::from_value(revision.clone()).map_err(RuntimeError::storage)?;
        if reference.workspace != workspace {
            return Err(RuntimeError::new(
                409,
                "Checkpoint message revision belongs to a different workspace",
            ));
        }
        let messages = database(store, workspace, &reference.conversation)?
            .checkpoint_messages(&reference)
            .map_err(RuntimeError::storage)?;
        snapshot["messages"] = Value::Array(messages);
    }
    Ok(())
}

fn snapshot_name(row: &Value) -> Result<Option<String>, RuntimeError> {
    let Some(path) = row["snapshot_file"].as_str() else {
        return Ok(None);
    };
    let name = format!("{}.json", sequence(row));
    if path
        .strip_prefix("snapshots/")
        .or_else(|| path.strip_prefix("snapshots\\"))
        != Some(name.as_str())
    {
        return Err(RuntimeError::bad_request(
            "Invalid checkpoint snapshot path",
        ));
    }
    Ok(Some(name))
}

fn read_snapshot_bytes(record: &Dir, name: &str) -> Result<Option<Vec<u8>>, RuntimeError> {
    let Some(directory) = files::child(record, "snapshots", false).map_err(storage)? else {
        return Ok(None);
    };
    files::read(&directory, name).map_err(storage)
}

fn load_snapshot(record: &Dir, row: &Value) -> Result<Option<Value>, RuntimeError> {
    let Some(name) = snapshot_name(row)? else {
        return Ok(None);
    };
    let contents = read_snapshot_bytes(record, &name)?
        .map(|bytes| serde_json::from_slice(&bytes).map_err(|error| storage(error.into())))
        .transpose()?;
    if (row["rust_snapshot_version"] == 1 || row["boundary"] == "before")
        && !contents
            .as_ref()
            .is_some_and(|value: &Value| value["rust_message_revision"].is_object())
    {
        return Err(RuntimeError::storage(
            "The checkpoint snapshot is missing its message revision",
        ));
    }
    Ok(contents)
}

fn restored_document(
    current: &Value,
    snapshot: Option<&Value>,
    row: &Value,
    id: &str,
    time: &str,
    versioning: Value,
    copy: bool,
) -> Result<LegacyDocument, RuntimeError> {
    let mut raw = current.clone();
    let messages = match snapshot.and_then(|snapshot| snapshot["messages"].as_array()) {
        Some(messages) => messages.clone(),
        None => {
            let count = row["message_index"]
                .as_i64()
                .or_else(|| row["message_index"].as_str()?.parse().ok())
                .unwrap_or(0)
                .saturating_add(1)
                .max(0);
            current["messages"]
                .as_array()
                .expect("validated conversation")
                .iter()
                .take(count as usize)
                .cloned()
                .collect()
        }
    };
    if let Some(snapshot) = snapshot {
        if let Some(metadata) = snapshot["metadata"].as_object() {
            let next = raw["metadata"]
                .as_object_mut()
                .expect("validated conversation");
            if row["boundary"] == "before" {
                next.retain(|key, _| immutable_metadata(key));
            }
            next.extend(
                metadata
                    .iter()
                    .filter(|(key, _)| !immutable_metadata(key))
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
        if let Some(title) = snapshot["title"].as_str() {
            raw["title"] = json!(title);
        }
    }
    if copy {
        raw["id"] = json!(id);
        raw["created_at"] = json!(time);
        raw["metadata"]
            .as_object_mut()
            .expect("validated conversation")
            .remove("runtime_message_queue");
    }
    raw["messages"] = json!(messages);
    raw["updated_at"] = json!(time);
    raw["metadata"]["total_messages"] = json!(messages.len());
    let tools: usize = messages
        .iter()
        .filter(|message| message["role"] == "assistant")
        .filter_map(|message| message["tool_calls"].as_array())
        .map(Vec::len)
        .sum();
    raw["metadata"]["total_tools"] = json!(tools);
    raw["metadata"]["versioning"] = versioning;
    if raw.get("todo_list").is_some() {
        raw["todo_list"] = Value::Null;
    }
    LegacyDocument::from_value(raw).map_err(legacy_error)
}

fn immutable_metadata(key: &str) -> bool {
    key.starts_with("frozen_")
        || key.starts_with("git_worktree")
        || matches!(
            key,
            "conversation_kind"
                | "runtime_message_queue"
                | "workspace_id"
                | "project_path"
                | "project_relative_path"
        )
}

fn put_json(
    tx: &mut Transaction<'_>,
    id: &str,
    path: &str,
    value: &Value,
) -> Result<(), RuntimeError> {
    tx.put(
        &format!("{id}/{path}"),
        serde_json::to_vec_pretty(value).map_err(|error| storage(error.into()))?,
    )
    .map_err(storage)
}

fn put_rows(tx: &mut Transaction<'_>, id: &str, rows: &[Value]) -> Result<(), RuntimeError> {
    tx.put(
        &format!("{id}/{INPUTS}"),
        files::encode_rows(rows).map_err(storage)?,
    )
    .map_err(storage)
}

fn as_u64(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}
