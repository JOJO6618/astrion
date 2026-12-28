use axum::{Json,Router,extract::{State,Path,Query,DefaultBodyLimit},http::StatusCode,routing::{get,post}};
use serde::Deserialize;
use serde_json::{Value,json};
use super::Asta;
use axum::response::{IntoResponse, Response, sse::{Event, KeepAlive, Sse}};
use futures_util::{StreamExt, stream};

type Reply=(StatusCode,Json<Value>);
pub(super) fn router(asta:Asta)->Router {
    Router::new().route("/api/asta",get(snapshot).patch(configure))
        .route("/api/asta/tasks", get(|State(asta):State<Asta>| blocking(move || asta.running_dispatches())))
        .route("/api/asta/workspaces", get(|State(asta):State<Asta>| blocking(move || asta.composer_workspaces())))
        .route("/api/asta/skills", get(|State(asta):State<Asta>| blocking(move || asta.composer_skills())))
        .route("/api/asta/compress", post(compress))
        .route("/api/asta/activity", get(activity))
        .route("/api/asta/avatar-poke",post(avatar_poke))
        .route("/api/asta/reset",post(reset))
        .route("/api/asta/messages",get(history).post(send))
        .route("/api/asta/media",post(upload_media).layer(DefaultBodyLimit::max(101*1024*1024)))
        .route("/api/asta/media/{id}",get(download_media))
        .route("/api/asta/changes",get(changes))
        .route("/api/asta/notifications/claim",post(claim_notifications))
        .route("/api/asta/notifications/{id}/ack",post(ack_notification))
        .route("/api/asta/welcome/retry",post(retry_welcome))
        .route("/api/asta/cards/{id}",get(card_details))
        .route("/api/asta/messages/{id}/files/{index}/open",post(open_attachment))
        .route("/api/asta/messages/{id}/files/{index}",get(download_attachment))
        .route("/api/asta/open-file", post(open_file_link))
        .route("/api/asta/cards/{id}/answer",post(answer))
        .route("/api/asta/cards/{id}/enable",post(enable_plan))
        .layer(DefaultBodyLimit::max(50*1024*1024)).with_state(asta)
}
async fn blocking(job:impl FnOnce()->Result<Value,String>+Send+'static)->Reply {
    match tokio::task::spawn_blocking(job).await {
        Ok(Ok(body))=>(StatusCode::OK,Json(body)),
        Ok(Err(error))=>(StatusCode::BAD_REQUEST,Json(json!({"success":false,"error":error}))),
        Err(error)=>(StatusCode::SERVICE_UNAVAILABLE,Json(json!({"success":false,"error":error.to_string()}))),
    }
}
#[derive(Deserialize)]
struct CompressRequest { conversation_id: String }
async fn compress(State(asta): State<Asta>, Json(request): Json<CompressRequest>) -> Reply {
    blocking(move || asta.request_manual_compression(&request.conversation_id)).await
}
async fn snapshot(State(asta):State<Asta>)->Reply{blocking(move||asta.snapshot()).await}
async fn activity(State(asta): State<Asta>) -> Response {
    let shutdown = asta.0.activity_shutdown.clone();
    let Ok(Ok((initial, receiver))) = tokio::task::spawn_blocking(move || asta.subscribe_activity()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let first = stream::once(async move {
        Event::default().retry(std::time::Duration::from_millis(500)).json_data(initial)
    });
    let updates = stream::unfold(receiver, |mut receiver| async {
        // On lag, reconnect to the current snapshot instead of replaying stale poses.
        let frame = receiver.recv().await.ok()?;
        Some((Event::default().json_data(frame), receiver))
    });
    Sse::new(first.chain(updates).take_until(shutdown.cancelled_owned()))
        .keep_alive(KeepAlive::default()).into_response()
}
async fn configure(State(asta):State<Asta>,Json(patch):Json<Value>)->Reply{blocking(move||asta.configure(&patch)).await}
#[derive(Deserialize)]
struct ResetRequest { kind: super::reset::ResetKind, conversation_id: String }
async fn reset(State(asta):State<Asta>,Json(request):Json<ResetRequest>)->Reply {
    blocking(move||asta.reset(request.kind,&request.conversation_id)).await
}
// A full reset can replace the timeline between the state and page requests.
// Bind replies to the actual conversation on both sides of the SQLite read.
fn scoped_timeline(asta: &Asta, read: impl FnOnce() -> Result<Value, String>) -> Result<Value, String> {
    asta.require_no_reset()?;
    let id = asta.state()?.conversation_id.clone();
    let mut data = read()?;
    asta.require_no_reset()?;
    if asta.state()?.conversation_id != id { return Err("Asta conversation changed".into()); }
    data["conversation_id"] = json!(id);
    Ok(data)
}
#[derive(Deserialize)]
struct Page {before:Option<i64>,limit:Option<usize>}
async fn history(State(asta): State<Asta>, Query(page): Query<Page>) -> Reply {
    blocking(move || scoped_timeline(&asta, || asta.history(page.before, page.limit.unwrap_or(60)))).await
}
#[derive(Deserialize)]
struct Cursor {after:i64}
async fn changes(State(asta): State<Asta>, Query(cursor): Query<Cursor>) -> Reply {
    blocking(move || scoped_timeline(&asta, || asta.0.timeline.changes(cursor.after))).await
}
async fn send(State(asta):State<Asta>,Json(payload):Json<Value>)->Reply{blocking(move||asta.accept_user(&payload)).await}
#[derive(Deserialize)]
struct AvatarPoke {
    conversation_id: String,
    context_reset_at: f64,
    streak_id: uuid::Uuid,
    count: u64,
}
async fn avatar_poke(State(asta): State<Asta>, Json(poke): Json<AvatarPoke>) -> Reply {
    blocking(move || asta.accept_avatar_poke(&poke.conversation_id, poke.context_reset_at, poke.streak_id, poke.count)).await
}
#[derive(Deserialize)]
struct Answer {option:usize}
async fn answer(State(asta):State<Asta>,Path(id):Path<String>,Json(answer):Json<Answer>)->Reply{blocking(move||asta.answer_card(&id,answer.option)).await}
#[derive(Deserialize)]
struct PlanVersion {revision:i64}
async fn enable_plan(State(asta):State<Asta>,Path(id):Path<String>,Json(version):Json<PlanVersion>)->Reply {
    match tokio::task::spawn_blocking(move||asta.enable_plan_card(&id,version.revision)).await {
        Ok(Ok(plan))=>(StatusCode::OK,Json(json!({"success":true,"plan":plan}))),
        Ok(Err(error))=>(StatusCode::from_u16(error.status).unwrap_or(StatusCode::BAD_REQUEST),Json(json!({"success":false,"error":error.to_string()}))),
        Err(error)=>(StatusCode::SERVICE_UNAVAILABLE,Json(json!({"success":false,"error":error.to_string()}))),
    }
}

async fn card_details(State(asta):State<Asta>,Path(id):Path<String>)->Reply{blocking(move||asta.card_details(&id)).await}
async fn open_attachment(State(asta):State<Asta>,Path((id,index)):Path<(String,usize)>)->Reply{blocking(move||asta.open_attachment(&id,index)).await}

#[derive(Deserialize)]
struct FileLink {
    path: std::path::PathBuf,
}

async fn open_file_link(State(asta): State<Asta>, Json(link): Json<FileLink>) -> Reply {
    blocking(move || {
        let path = link.path.to_str().filter(|_| link.path.is_absolute()).ok_or("An absolute file path is required")?;
        asta.open_authorized_file(path)
    }).await
}

async fn retry_welcome(State(asta):State<Asta>)->Reply{blocking(move||asta.retry_welcome()).await}

async fn claim_notifications(State(asta):State<Asta>)->Reply{blocking(move||asta.claim_notifications()).await}
#[derive(Deserialize)]
struct NoticeAck{token:String,error:Option<String>}
async fn ack_notification(State(asta):State<Asta>,Path(id):Path<String>,Json(ack):Json<NoticeAck>)->Reply{blocking(move||asta.ack_notification(&id,&ack.token,ack.error.as_deref())).await}

async fn upload_media(State(asta):State<Asta>, form:Result<axum::extract::Multipart,axum::extract::multipart::MultipartRejection>)->axum::response::Response {
    crate::chat_mode::media_http::upload_at(asta.0.catalog.host_data_dir().to_owned(),form).await
}
async fn download_media(State(asta):State<Asta>,Path(id):Path<String>,headers:axum::http::HeaderMap)->Response {
    crate::chat_mode::media_http::download_at(asta.0.catalog.host_data_dir().to_owned(),id,headers).await
}

async fn download_attachment(
    State(asta): State<Asta>, Path((id, index)): Path<(String, usize)>, headers: axum::http::HeaderMap,
) -> Response {
    match tokio::task::spawn_blocking(move || asta.download_attachment(&id, index)).await {
        Ok(Ok((file, name))) => crate::web_status::attachment_response(file, name, &headers).await,
        _ => (StatusCode::NOT_FOUND, Json(json!({"success":false,"error":"Attachment unavailable"}))).into_response(),
    }
}
