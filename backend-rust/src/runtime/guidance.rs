//! Guidance is accepted only while an Agent task owns the original conversation writer.

pub(crate) mod media;

use std::{collections::HashSet, path::Path as FsPath};

use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, Path, State, rejection::JsonRejection},
    http::StatusCode,
    routing::post,
};
use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};
use serde_json::{Value, json};
use uuid::{Builder, Uuid};
use tokio_util::sync::CancellationToken;

use crate::{
    approval::ApprovalPrincipal, legacy::LegacyDocument, workspace_catalog::RegisteredWorkspace,
};

use super::{
    Runtime, RuntimeError, Status, Store, Task, now,
    verify_workspace_binding,
};

const MAX_QUEUED: usize = 5;
pub(super) const ATTACHMENT_PROMPT: &str = "请查看本次附带的附件。";
pub(super) const QUEUE: &str = "runtime_message_queue";

pub(crate) use crate::process_runtime::interrupted_tool;

pub(super) async fn cancellable_tool(
    interrupt: &CancellationToken, call: impl std::future::Future<Output = Value>,
) -> Value {
    tokio::select! {
        biased;
        _ = interrupt.cancelled() => interrupted_tool(),
        result = call => result,
    }
}

pub(super) fn skipped_tool() -> Value {
    json!({"success":false,"error_code":"skipped_by_guidance",
        "message":"用户发送了引导消息，此工具尚未执行。请根据用户的最新引导继续工作。"})
}

/// Install after Gateway authentication and workspace selection.
pub fn router(runtime: Runtime) -> Router {
    Router::new()
        .route("/api/tasks/{id}/runtime_guidance", post(enqueue))
        .layer(DefaultBodyLimit::max(50 * 1024 * 1024))
        .with_state(runtime)
}

type Reply = (StatusCode, Json<Value>);

async fn enqueue(
    State(runtime): State<Runtime>,
    Extension(principal): Extension<ApprovalPrincipal>,
    Extension(workspace): Extension<RegisteredWorkspace>,
    Path(id): Path<String>,
    body: Result<Json<Value>, JsonRejection>,
) -> Reply {
    let Json(payload) = match body {
        Ok(payload) => payload,
        Err(error) => {
            return (
                error.status(),
                Json(json!({"success":false,"error":error.body_text()})),
            );
        }
    };
    let result = tokio::task::spawn_blocking(move || {
        if principal.workspace_id()!=workspace.id { return Err(RuntimeError::new(403,"Guidance workspace mismatch")); }
        runtime.enqueue_guidance(&workspace,&id,&payload,None,None)
    }).await;
    match result {
        Ok(Ok(body)) => (StatusCode::OK, Json(body)),
        Ok(Err(error)) => failed(error),
        Err(_) => failed(RuntimeError::new(500, "Runtime operation interrupted")),
    }
}

impl Runtime {
    pub(crate) fn enqueue_guidance(&self,workspace:&RegisteredWorkspace,id:&str,payload:&Value,
        identity:Option<(&str,Option<&str>)>, asta_preferences: Option<&Value>)->Result<Value,RuntimeError> {
        let mut item = guidance_item(payload)?;
        if let Some((id,source))=identity {
            item["id"]=json!(id);
            item["source"]=json!(if source.is_some(){"asta_notice"}else{"asta_human"});
            item["host_source"]=json!(source);
            if source == Some("asta_dispatch") {
                item["asta_sender"] = payload["asta_sender"].clone();
            }
            if source.is_none() && let Some(notice) = payload["composer_notice"].as_str() {
                item["composer_notice"] = json!(notice);
            }
            if source.is_none() && let Some(preferences) = asta_preferences {
                item[super::asta::personalization::INPUT] = preferences.clone();
            }
            if payload["message"].as_str().is_some_and(|text|!text.trim().is_empty()){item["text"]=payload["message"].clone();}
        }
        let mut store = self.store()?;
        verify_workspace_binding(&store, &workspace.id, Some(&workspace.path))?;
        let task = store
            .tasks
            .get(id)
            .filter(|task| task.workspace_id == workspace.id)
            .ok_or_else(RuntimeError::task_not_found)?;
        if task.status != Status::Running
            || task.cancel_requested
            || task.guidance_closed
            || payload.get("conversation_id").is_some_and(|value| {
                truthy(value) && value.as_str() != Some(task.conversation_id.as_str())
            })
        {
            return Err(RuntimeError::new(
                409,
                "Task has ended; cannot append guidance",
            ));
        }
        if task.guidance_count >= MAX_QUEUED {
            return Err(RuntimeError::new(409, "Guidance queue is full (max 5)"));
        }
        let immediate = crate::web_assets::personalization::immediate_guidance(&store.data_dir)
            .map_err(RuntimeError::storage)?;
        if has_attachments(&item) && self.attachments_are_local_only(&task.workspace_id, &task.conversation_id)? {
            item["local_attachments_only"] = json!(true);
            item["media_paths_only"] = json!(true);
        }
        let grants = super::file_attachments::prepare(&store, &workspace.path, &task.conversation_id, &payload)?;
        if !grants.is_empty() { item[super::file_attachments::GRANTS] = json!(grants); }
        let path = store.conversation_path(&task.workspace_id,&task.conversation_id)?;
        let mut db=crate::conversation_db::Database::open(path.parent().unwrap()).map_err(RuntimeError::storage)?;
        let mut state=db.field(&task.conversation_id,"metadata",QUEUE).map_err(RuntimeError::storage)?.unwrap_or_default();
        if !state.is_object() {
            state = json!({"pending":[],"guidance":[],"paused":false});
        }
        let selected = match super::ultra::selection(&payload)? {
            Some(snapshot) => snapshot,
            None => db.field(&task.conversation_id, "metadata", "ultra_selected")
                .map_err(RuntimeError::storage)?.and_then(|v| v.as_bool()).unwrap_or(false),
        };
        item["ultra_selected"] = json!(selected);
        let queued = ensure_array(&mut state["guidance"]);
        if queued.iter().any(|previous|previous["id"]==item["id"]) {return Ok(json!({"success":true,"duplicate":true}));}
        queued.push(item);
        let count = task.guidance_count + 1;
        db.set_field(&task.conversation_id,"metadata",QUEUE,&state).map_err(RuntimeError::storage)?;
        let task = store.tasks.get_mut(id).expect("task is locked");
        task.guidance_count = count;
        if immediate {
            task.guidance_interrupt.cancel();
        }
        task.updated_at = now();
        Ok(json!({"success":true,"data":{"task_id":id,"queued_count":count}}))
    }
}

/// Queue a server-authored goal notice without interrupting the model/tool batch.
/// The Runtime writer lock also protects the matching guidance_count increment.
pub(super) fn enqueue_goal_notice(store: &Store, task: &Task, notice: &Value) -> Result<(), RuntimeError> {
    if task.kind != "chat" || task.status != Status::Running || task.cancel_requested || task.guidance_closed {
        return Err(RuntimeError::new(409, "当前任务正在结束或压缩，请稍后修改目标"));
    }
    if task.guidance_count >= MAX_QUEUED {
        return Err(RuntimeError::new(409, "待处理消息已满，请稍后修改目标"));
    }
    let path = store.conversation_path(&task.workspace_id, &task.conversation_id)?;
    let mut db = crate::conversation_db::Database::open(path.parent().unwrap()).map_err(RuntimeError::storage)?;
    let mut state = db.field(&task.conversation_id, "metadata", QUEUE).map_err(RuntimeError::storage)?.unwrap_or_default();
    if !state.is_object() { state = json!({"pending":[],"guidance":[],"paused":false}); }
    ensure_array(&mut state["guidance"]).push(json!({
        "id":notice["message_id"], "source":"goal_update", "created_at":now(),
        "text":notice["content"], "notice":notice,
    }));
    db.set_field(&task.conversation_id, "metadata", QUEUE, &state).map_err(RuntimeError::storage)
}

fn failed(error: RuntimeError) -> Reply {
    (
        StatusCode::from_u16(error.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(json!({"success":false,"error":error.message})),
    )
}

fn guidance_item(payload: &Value) -> Result<Value, RuntimeError> {
    if !payload.is_object() && !payload.is_null() {
        return Err(RuntimeError::bad_request("Expected a guidance object"));
    }
    let text = match payload.get("message").filter(|value| truthy(value)) {
        Some(value) => value
            .as_str()
            .ok_or_else(|| RuntimeError::bad_request("Guidance message must be text"))?,
        None => "",
    };
    let files = file_paths(payload);
    let (mut images, mut videos) = (Vec::new(), Vec::new());
    for (default_kind, values) in [("image", &payload["images"]), ("video", &payload["videos"])] {
        for item in entries(values) {
            let kind = media::path_kind(media_path(item)).unwrap_or(default_kind);
            let group = if kind == "image" {
                &mut images
            } else {
                &mut videos
            };
            group.push(item.clone());
        }
    }
    if text.trim().is_empty() && images.is_empty() && videos.is_empty() && files.is_empty() {
        return Err(RuntimeError::bad_request(
            "Guidance content cannot be empty",
        ));
    }
    let mut item = json!({
        "id":Uuid::new_v4(),"source":"guidance","created_at":0,
        "text":if text.trim().is_empty() { ATTACHMENT_PROMPT } else { text },
        "media_paths_only":truthy(&payload["media_paths_only"]),
    });
    for (key, values) in [
        ("files", json!(files)),
        ("images", json!(images)),
        ("videos", json!(videos)),
    ] {
        if !entries(&values).is_empty() {
            item[key] = values;
        }
    }
    Ok(item)
}

pub(super) fn file_paths(payload: &Value) -> Vec<&str> {
    let host_files = entries(&payload["host_files"]);
    let mut unique = HashSet::new();
    entries(&payload["files"]).iter().filter_map(|value| {
        let file = value.as_str()?;
        if host_files.contains(value) { return Some(file); }
        let file = file.trim();
        (!file.is_empty() && file.chars().count() <= 500).then_some(file)
    }).filter(|file| unique.insert(*file)).take(9).collect()
}

fn media_path(item: &Value) -> &str {
    item.as_str()
        .or_else(|| item["path"].as_str())
        .unwrap_or_default()
        .trim()
}

pub(super) fn has_attachments(payload: &Value) -> bool {
    ["images", "videos", "files"].iter().any(|field| !entries(&payload[*field]).is_empty())
}

#[derive(Clone, Copy, Default)]
pub(super) struct MediaInput {
    pub images: bool,
    pub videos: bool,
}

pub(super) fn initial_media(
    payload: &Value, mut user: Value, data: &FsPath, workspace: &FsPath, execution_root: &FsPath,
    document: &LegacyDocument, local_only: bool, input: MediaInput,
) -> Result<(Vec<Value>, Vec<Value>), RuntimeError> {
    let item = guidance_item(payload)?;
    if user["message_id"].is_null() {
        user["message_id"] = json!(format!("msg_{}", Uuid::new_v4().simple()));
    }
    let mut writer = media::Writer::new(data, workspace, execution_root, document.raw());
    let durable = attachment_messages(&mut writer, user, &item, local_only, input)?;
    let model = model_media(&durable, data, workspace, execution_root, document.raw());
    writer.publish_index(document.source_id(), &durable).map_err(RuntimeError::storage)?;
    Ok((durable, model))
}

fn attachment_messages(writer: &mut media::Writer<'_>, mut user: Value, item: &Value, local_only: bool, input: MediaInput) -> Result<Vec<Value>, RuntimeError> {
    let images = entries(&item["images"]);
    let videos = entries(&item["videos"]);
    let asta = user["metadata"]["asta_user"] == true;
    let files = entries(&item["files"]);
    let local_only = local_only || item["local_attachments_only"] == true;
    let paths_only = local_only || truthy(&item["media_paths_only"]);
    if !images.is_empty() {
        user["images"] = json!(images);
    }
    if !videos.is_empty() {
        user["videos"] = json!(videos);
    }
    user["metadata"]["files"] = json!(files);
    user["metadata"]["media_paths_only"] = json!(paths_only);
    // Select by original position before reading blobs. Missing or duplicate files
    // must not move later attachments into the model's context during replay.
    let image_count = if !paths_only && input.images { images.len().min(9) } else { 0 };
    let video_count = usize::from(!paths_only && input.videos && images.is_empty() && !videos.is_empty());
    if !images.is_empty() || !videos.is_empty() {
        user["metadata"]["direct_media"] = json!({"image":image_count,"video":video_count});
    }
    if !videos.is_empty() && video_count == 0 {
        user["metadata"]["video_paths_only"] = json!(true);
    }
    writer.store(&mut user, images, videos)?;
    let mut durable = vec![user];
    if local_only && has_attachments(item) {
        let mut seen = HashSet::new();
        let paths = images.iter().chain(videos).map(media_path).chain(files.iter().filter_map(Value::as_str))
            .filter(|path| !path.is_empty() && !path.starts_with("data:") && seen.insert(*path));
        let text = format!("本条消息的附件保存在控制电脑上。查看原件请先切回本地工作区。{}", path_lines(paths));
        durable.push(runtime_message("file_paths", &text, "hidden"));
        return Ok(durable);
    }
    let mut included = String::new();
    let mut deferred = String::new();
    for (label, items, count) in [("图片", images, image_count), ("视频", videos, video_count)] {
        for (index, item) in items.iter().enumerate() {
            let path = match (asta, item["media_id"].as_str()) {
                (true, Some(id)) => format!("/api/asta/media/{id}"),
                _ => media_path(item).to_owned(),
            };
            if path.is_empty() || path.starts_with("data:") { continue; }
            let target = if index < count { &mut included } else { &mut deferred };
            target.push_str(&format!("\n- {label} {} `{path}`", index + 1));
        }
    }
    if !included.is_empty() {
        durable.push(runtime_message("media_paths", &format!(
            "以下媒体已随消息提供。已能看到的内容无需重复读取，路径可用于裁切、放大或引用。{included}"), "hidden"));
    }
    if !deferred.is_empty() {
        let tool = if asta { "可将下列链接作为 read_mediafile 的 path。" } else { "请按需使用当前可用的工具。" };
        durable.push(runtime_message("file_paths", &format!(
            "以下附件仅提供路径，尚未进入你的上下文，需要调用工具阅读。{tool}{deferred}"), "hidden"));
    }
    let paths = path_lines(files.iter().filter_map(Value::as_str));
    if !paths.is_empty() {
        let text = format!("本次消息附带的文件路径：{paths}");
        #[cfg(windows)]
        let text = windows_attachment_paths(text, files);
        durable.push(runtime_message("file_paths", &text, "hidden"));
    }
    Ok(durable)
}

#[cfg(windows)]
fn windows_attachment_paths(mut text: String, files: &[Value]) -> String {
    let paths = files.iter().filter_map(Value::as_str).filter_map(|path| {
        let wsl = crate::process_runtime::windows_plan::wsl_path(path).ok()?;
        Some(format!("\n- `{path}` → `{wsl}`"))
    }).collect::<String>();
    if !paths.is_empty() {
        text.push_str("\n若命令在 Windows 的 WSL 沙箱中执行，请使用以下路径：");
        text.push_str(&paths);
    }
    text
}

fn model_media(durable: &[Value], data: &FsPath, workspace: &FsPath, execution_root: &FsPath, document: &Value) -> Vec<Value> {
    let mut model: Vec<_> = durable.iter()
        .map(crate::legacy::dispatch::user_message).collect();
    let media_document = json!({"messages":durable,"metadata":{"conversation_transfer":document["metadata"]["conversation_transfer"]}});
    crate::legacy::media::attach(&media_document, &mut model, data, workspace, execution_root);
    model
}

fn entries(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn ensure_array(value: &mut Value) -> &mut Vec<Value> {
    if !value.is_array() {
        *value = json!([]);
    }
    value.as_array_mut().expect("array")
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_none_or(|n| n != 0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

/// Goal edits are accepted notifications, never recoverable composer drafts.
pub fn queue_snapshot(state: &Value, include_guidance: bool) -> Value {
    let mut snapshot = persisted_queue_snapshot(state, include_guidance);
    ensure_array(&mut snapshot["messages"]).retain(|item| item["source"] != "goal_update");
    snapshot
}

/// Python carries older text guidance entries without IDs. Keep their draft recovery IDs stable.
fn persisted_queue_snapshot(state: &Value, include_guidance: bool) -> Value {
    let mut messages = entries(&state["pending"]).to_vec();
    if include_guidance {
        for (index, raw) in entries(&state["guidance"]).iter().enumerate() {
            let mut item = match raw {
                Value::Object(_) => raw.clone(),
                Value::String(text) => json!({"text":text}),
                _ => continue,
            };
            let Some(text) = item["text"].as_str().filter(|text| !text.trim().is_empty()) else {
                continue;
            };
            let mut digest = Context::new(&SHA1_FOR_LEGACY_USE_ONLY);
            digest.update(Uuid::NAMESPACE_URL.as_bytes());
            digest.update(format!("guidance:{index}:{text}").as_bytes());
            let id = Builder::from_sha1_bytes(
                digest.finish().as_ref()[..16]
                    .try_into()
                    .expect("SHA-1 has 20 bytes"),
            )
            .into_uuid();
            let item_fields = item.as_object_mut().expect("guidance object");
            item_fields.remove(super::file_attachments::GRANTS);
            item_fields.entry("id").or_insert_with(|| json!(id));
            item_fields.entry("created_at").or_insert(json!(0));
            item_fields.entry("source").or_insert(json!("guidance"));
            messages.push(item);
        }
    }
    json!({"messages":messages,"paused":truthy(&state["paused"])})
}

/// Keep previous tasks' guidance recoverable while the current writer injects its own items.
pub(super) fn admit(document: &mut Value, task: &mut Task) -> Vec<Value> {
    let state = &mut document["metadata"][QUEUE];
    let mut recovered = Vec::new();
    for key in ["pending", "guidance"] {
        if let Some(items) = state[key].as_array_mut() {
            items.retain(|item| {
                if item["source"] == "goal_update" && item["notice"].is_object() {
                    recovered.push(item["notice"].clone());
                    false
                } else { true }
            });
        }
    }
    task.guidance_inherited = entries(&state["guidance"]).len();
    task.runtime_queue = queue_snapshot(state, false);
    recovered
}

pub(super) fn finish(
    store: &Store,
    task: &Task,
    paused: bool,
    mut messages: Vec<Value>,
    ts: f64,
    work: Option<(&str, &Value)>,
) -> Result<(Value, Vec<Value>), RuntimeError> {
    let mut notices = Vec::new();
    let has_queue = task.guidance_count != 0
        || task.guidance_inherited != 0
        || !entries(&task.runtime_queue["messages"]).is_empty()
        || truthy(&task.runtime_queue["paused"]);
    let queue = if has_queue {
        let (header, _) = store.header(&task.workspace_id, &task.conversation_id)?;
        let mut queue = persisted_queue_snapshot(&header["metadata"][QUEUE], true);
        // A saved goal edit is a durable notification, not an unsent draft. If
        // cancellation wins the boundary, append it once when the writer finishes.
        ensure_array(&mut queue["messages"]).retain(|item| {
            if item["source"] == "goal_update" && item["notice"].is_object() {
                notices.push(item["notice"].clone());
                false
            } else { true }
        });
        queue["paused"] = json!(paused);
        queue
    } else {
        task.runtime_queue.clone()
    };
    messages.extend(notices.iter().cloned());
    let main_task = task.kind == "chat";
    if task.asta || main_task || has_queue || !messages.is_empty() {
        store.append_with_metadata(&task.workspace_id, &task.conversation_id, messages, ts, None, None, work, |meta| {
            if task.asta {meta["asta_active_task"]=Value::Null;}
            if main_task {
                crate::conversation_idle::record_finish(meta, ts);
            }
            if has_queue {
                meta[QUEUE] = json!({"pending":queue["messages"],"guidance":[],"paused":paused});
            }
        })?;
    }
    Ok((queue, notices))
}

struct NextRound {
    anchor: String,
    started_at: f64,
    previous: (String, Value),
}

// Only a completed text response can hand off to a new reply. Tool batches
// include their results, and interrupted streams have no preceding message.
fn next_round(task: &Task, preceding: &[Value], durable: &mut [Value], ts: f64) -> Option<NextRound> {
    let [reply] = preceding else { return None };
    if task.asta || reply["role"] != "assistant" || !entries(&reply["tool_calls"]).is_empty()
        || reply["content"].as_str().is_none_or(|s| s.trim().is_empty())
    {
        return None;
    }
    let mut inputs = durable.iter_mut().rev().filter(|m| m["metadata"]["source"] == "guidance");
    let last = inputs.next()?;
    let anchor = last["message_id"].as_str()?.to_owned();
    let previous = task.work_summary(ts)?;
    last["metadata"]["starts_work"] = json!(true);
    // Earlier inputs stay visible between replies without owning a timer.
    for input in inputs {
        input["metadata"]["guidance_lead_in"] = json!(true);
    }
    Some(NextRound { anchor, started_at: ts, previous })
}

#[derive(Default)]
pub(super) struct Consumed {
    next_round: Option<NextRound>,
    actor_anchor: Option<String>,
    durable: Vec<Value>,
    model: Vec<Value>,
}

impl Consumed {
    pub(super) fn publish(self, task: &mut Task) -> Vec<Value> {
        task.guidance_count = 0;
        if task.guidance_interrupt.is_cancelled() {
            task.guidance_interrupt = CancellationToken::new();
        }
        if let Some(anchor) = self.actor_anchor { task.actor_anchor = Some(anchor); }
        if let Some(round) = self.next_round {
            task.publish_work_summary(Some(round.previous), round.started_at);
            task.start_work_round(&round.anchor, round.started_at);
        }
        for mut message in self.durable {
            if message["metadata"]["starts_work"] == true && message["metadata"]["source"] == "guidance" {
                message["metadata"]["work_timer"] = task.running_timer();
            }
            let metadata = &message["metadata"];
            if metadata["source"] == "ultra_mode" || super::asta::personalization::is_notice(&message) { continue; }
            if super::asta::time_notice::is_notice(&message) || (task.asta && metadata["source"] == "runtime_notice") { continue; }
            let mut event = metadata.as_object().expect("guidance metadata").clone();
            event.insert("metadata".into(), metadata.clone());
            for key in ["message_id", "content"] {
                event.insert(key.into(), message[key].clone());
            }
            for key in ["images", "videos"] {
                event.insert(key.into(), json!(entries(&message[key])));
            }
            event.insert("message".into(), message["content"].clone());
            task.emit("user_message", Value::Object(event));
        }
        self.model
    }
}

/// Commit the complete model boundary, injected messages and queue removal in one document.
pub(super) fn consume(
    store: &Store,
    task: &Task,
    preceding: &[Value],
    ts: f64,
    local_only: bool,
) -> Result<Consumed, RuntimeError> {
    let (document, prior_count) = store.header(&task.workspace_id,&task.conversation_id)?;
    let state = &document["metadata"][QUEUE];
    let mut durable = Vec::new();
    let workspace = &store.workspaces[&task.workspace_id];
    let execution_root = task.execution_root.as_deref().unwrap_or(workspace);
    let mut media = media::Writer::new(&store.data_dir, workspace, execution_root, &document);
    let (inherited, accepted) = entries(&state["guidance"])
        .split_at_checked(task.guidance_inherited)
        .filter(|(_, accepted)| accepted.len() == task.guidance_count)
        .ok_or_else(|| {
            RuntimeError::storage("Guidance queue changed while the task was running")
        })?;
    let grants = super::file_attachments::queued(store, workspace, &task.conversation_id, accepted)?;
    use super::asta::personalization;
    let mut preferences_baseline = document["metadata"][personalization::BASELINE].clone();
    let mut effective = document["metadata"]["ultra_effective"] == true;
    for item in accepted {
        if item["source"] == "goal_update" && item["notice"].is_object() {
            durable.push(item["notice"].clone());
            continue;
        }
        let raw_text = item.as_str().or_else(||item["text"].as_str()).unwrap_or_default();
        let asta=matches!(item["source"].as_str(),Some("asta_human"|"asta_notice"));
        let text=raw_text;
        if text.trim().is_empty() {continue;}
        let mut user = if asta {
            json!({"message_id":item["id"],"role":"user","content":text,
                "metadata":if item["source"]=="asta_human" {json!({"asta_user":true})}
                    else {json!({
                        "source":item["host_source"],
                        "runtime_injected":true,
                        "is_auto_generated":true,
                        "starts_work":false,
                    })}})
        } else if matches!(item["source"].as_str(), None | Some("guidance")) {
            json!({"message_id":Uuid::new_v4(),"role":"user","content":text,
                "metadata":{"source":"guidance","message_source":"guidance","visibility":"chat",
                    "runtime_guidance":true,"runtime_guidance_original":text,"starts_work":false,"inline":true}})
        } else { runtime_message(item["source"].as_str().unwrap_or("runtime_notice"), text, "chat") };
        if item["source"] == "asta_notice" && item["host_source"] == "asta_dispatch" {
            user["metadata"]["asta_sender"] = item["asta_sender"].clone();
            user["metadata"]["asta_dispatch"] = json!(true);
            user["metadata"]["message_source"] = json!("asta_dispatch");
        }
        if task.asta && item["source"] == "asta_human"
            && let Some(input) = item.get(personalization::INPUT)
            && let Some(notice) = personalization::notice(&mut preferences_baseline, input)?
        {
            durable.push(notice);
        }
        if task.asta && item["source"] == "asta_notice"
            && let Some(time) = super::asta::time_notice::before(&user)
        {
            durable.push(time);
        }
        durable.extend(attachment_messages(&mut media, user, item, local_only, task.media_input)?);
        if task.asta && item["source"] == "asta_human" && let Some(text) = item["composer_notice"].as_str() {
            durable.push(json!({"role":"user","content":text,"message_id":Uuid::new_v4(),
                "metadata":{"visibility":"hidden","source":"runtime_notice","message_source":"runtime_notice","starts_work":false}}));
        }
        if let Some(selected) = item["ultra_selected"].as_bool()
            && let Some(notice) = super::ultra::apply(&mut effective, selected)
        {
            durable.push(notice);
        }
    }
    let next_round = next_round(task, preceding, &mut durable, ts);
    let model = model_media(&durable, &store.data_dir, workspace, execution_root, &document);
    let messages = preceding.iter().chain(&durable).cloned().collect();
    let inherited = json!(inherited);
    let work = next_round.as_ref().map(|round| (round.previous.0.as_str(), &round.previous.1));
    store.append_with_metadata(&task.workspace_id,&task.conversation_id,messages,ts,None,None,work,|meta| {
        if task.asta && !preferences_baseline.is_null() {
            meta[personalization::BASELINE] = preferences_baseline;
        }
        meta["ultra_effective"] = json!(effective);
        meta[QUEUE]["guidance"]=inherited;
        super::file_attachments::merge(meta, grants);
    })?;
    // Blob paths in the committed document resolve even if the derived index is unavailable.
    if let Err(error) = media.publish_index(&task.conversation_id, &durable) {
        eprintln!("Could not update guidance media index: {error}");
    }
    let mut actor_anchor = None;
    if document["metadata"]["versioning"]["enabled"] == true {
        let (before, _) = store.header(&task.workspace_id, &task.conversation_id)?;
        for (offset, message) in durable.iter().enumerate().filter(|(_, m)| m["metadata"]["source"] == "guidance") {
            let anchor = message["message_id"].as_str().ok_or_else(|| RuntimeError::storage("Guidance has no message ID"))?;
            let text = message["metadata"]["runtime_guidance_original"].as_str().unwrap_or_default();
            actor_anchor = super::versioning::record_input(store, task, &before, prior_count + preceding.len() + offset, anchor, text)?;
        }
    }
    Ok(Consumed { durable, model, actor_anchor, next_round })
}

fn runtime_message(source: &str, text: &str, visibility: &str) -> Value {
    json!({
        "message_id":Uuid::new_v4(),"role":"user","content":format!("[系统通知|{source}]\n{text}"),
        "metadata":{
            "runtime_injected":true,"source":source,"inline":true,"is_auto_generated":true,
            "auto_message_type":format!("runtime_{source}"),"message_source":source,
            "runtime_guidance":true,"runtime_guidance_original":text,"visibility":visibility,
            "starts_work":false,
        },
    })
}

fn path_lines<'a>(paths: impl IntoIterator<Item = &'a str>) -> String {
    paths
        .into_iter()
        .map(|path| format!("\n- `{path}`"))
        .collect()
}

impl Runtime {
    pub(super) fn guidance_interrupt(&self, id: &str) -> Result<CancellationToken, String> {
        let mut store = self.store().map_err(|error| error.message)?;
        Ok(super::writable_task(&mut store, id)?.guidance_interrupt.clone())
    }

    /// At a model boundary, consume queued urgent input with no assistant message.
    /// Persist before publishing the reset and user events so refresh sees the same history.
    pub(super) fn consume_interrupted_guidance(
        &self, id: &str, reset_stream: Option<bool>,
    ) -> Result<(CancellationToken, Vec<Value>), String> {
        let mut store = self.store().map_err(|error| error.message)?;
        let task = super::writable_task(&mut store, id)?;
        if !task.guidance_interrupt.is_cancelled() {
            return Ok((task.guidance_interrupt.clone(), Vec::new()));
        }
        let local_only = self.attachments_are_local_only(&task.workspace_id, &task.conversation_id)
            .map_err(|error| error.message)?;
        let consumed = consume(&store, &store.tasks[id], &[], now(), local_only).map_err(|error| error.message)?;
        let task = store.tasks.get_mut(id).expect("task is locked");
        if let Some(has_output) = reset_stream {
            task.emit("stream_reset", json!({"reason":"guidance","has_output":has_output}));
        }
        let messages = consumed.publish(task);
        task.checkpoint_events();
        Ok((task.guidance_interrupt.clone(), messages))
    }

    pub(super) async fn guidance_after_response(
        &self,
        id: &str,
        preceding: Option<Value>,
    ) -> Result<Vec<Value>, String> {
        let runtime = self.clone();
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            let mut store = runtime.store().map_err(|error| error.message)?;
            let task = super::writable_task(&mut store, &id)?;
            if task.guidance_count == 0 {
                task.guidance_closed = true;
                return Ok(Vec::new());
            }
            let preceding: Vec<_> = preceding.into_iter().collect();
            let local_only = runtime.attachments_are_local_only(&task.workspace_id, &task.conversation_id)
                .map_err(|error| error.message)?;
            let consumed = consume(&store, &store.tasks[&id], &preceding, now(), local_only)
                .map_err(|error| error.message)?;
            let task = store.tasks.get_mut(&id).expect("task is locked");
            let model = consumed.publish(task);
            task.checkpoint_events();
            Ok(model)
        })
        .await
        .map_err(|_| "Guidance writer exited unexpectedly".to_owned())?
    }
}

#[cfg(test)]
#[path = "../../../test/2026-12-02_AstrionRemote/controller_attachments.rs"]
mod controller_attachment_tests;

#[cfg(test)]
#[path = "../../../test/2026-12-21_Agent视频理解/attachments.rs"]
mod video_attachment_tests;

#[cfg(test)]
#[path = "../../../test/2026-12-30_MediaRouting/routing.rs"]
mod media_routing_tests;
