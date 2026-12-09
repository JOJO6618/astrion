use super::*;
use std::sync::Arc;
use tokio::sync::{Semaphore,mpsc};
use axum::{Router,routing::post};

async fn fixture()->(Fixture,Asta,Arc<Semaphore>,mpsc::UnboundedReceiver<Value>,tokio::task::JoinHandle<()>) {
    let fixture=Fixture::new();let permits=Arc::new(Semaphore::new(0));let(send,receive)=mpsc::unbounded_channel();
    let app=Router::new().route("/chat/completions",post({let permits=permits.clone();move|axum::Json(body):axum::Json<Value>|{
        let permits=permits.clone();let send=send.clone();async move{
            send.send(body).unwrap();permits.acquire().await.unwrap().forget();
            ([("content-type","text/event-stream")],"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"internal completion\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n")
        }
    }}));
    let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();let base=format!("http://{}",listener.local_addr().unwrap());
    let server=tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":base,"apikey":"synthetic"}]})).unwrap();
    let service=fixture.service(Runtime::open(&fixture.data).unwrap());service.configure(&json!({"enabled":true,"model":"fixture"})).unwrap();
    {let mut saved=service.state().unwrap();saved.welcomed=true;service.persist(&saved).unwrap();}
    (fixture,service,permits,receive,server)
}
async fn received(requests:&mut mpsc::UnboundedReceiver<Value>)->Value {tokio::time::timeout(std::time::Duration::from_secs(10),requests.recv()).await.unwrap().unwrap()}
async fn finished(service:&Asta) {tokio::time::timeout(std::time::Duration::from_secs(10),async{while service.snapshot().unwrap()["running"]==true{tokio::time::sleep(std::time::Duration::from_millis(5)).await;}}).await.unwrap();}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn asta_busy_unconsumed_plan_cancel_does_not_stop_human_or_claim_success() {
    let(_fixture,service,permits,mut requests,server)=fixture().await;
    service.accept_user(&json!({"message_id":"human","message":"continue human work"})).unwrap();service.flush().unwrap();received(&mut requests).await;
    let human=service.snapshot().unwrap()["task_id"].as_str().unwrap().to_owned();
    let request=request();service.start_plan(&request).unwrap();service.flush().unwrap();assert_eq!(service.observe_plan(&request).unwrap().state,RunState::Waiting);
    service.cancel_plan(&request).unwrap();assert!(!service.0.runtime.store().unwrap().tasks[&human].cancel_requested);
    assert_eq!(service.0.runtime.store().unwrap().tasks[&human].guidance_count,0);
    permits.add_permits(1);finished(&service).await;
    assert_eq!(service.observe_plan(&request).unwrap().state,RunState::Stopped);
    assert!(!service.0.runtime.store().unwrap().has_user_message_id("asta",&service.state().unwrap().conversation_id,"schedule-plan-occurrence-one").unwrap());
    assert!(requests.try_recv().is_err());server.abort();
}

#[tokio::test(flavor="multi_thread",worker_threads=2)]
async fn asta_consumed_busy_plan_cancel_is_guidance_and_owned_plan_stops() {
    let(_fixture,service,permits,mut requests,server)=fixture().await;
    service.accept_user(&json!({"message_id":"human","message":"continue human work"})).unwrap();service.flush().unwrap();received(&mut requests).await;
    let human=service.snapshot().unwrap()["task_id"].as_str().unwrap().to_owned();let request=request();service.start_plan(&request).unwrap();service.flush().unwrap();
    permits.add_permits(1);let next=received(&mut requests).await;assert!(next.to_string().contains("schedule-plan-occurrence-one")||next.to_string().contains("Inspect the task"));
    assert_eq!(service.observe_plan(&request).unwrap().state,RunState::Running);
    service.cancel_plan(&request).unwrap();service.flush().unwrap();assert!(!service.0.runtime.store().unwrap().tasks[&human].cancel_requested);
    permits.add_permits(1);let next=received(&mut requests).await;assert!(next.to_string().contains("schedule_cancel"));
    permits.add_permits(1);finished(&service).await;
    let mut owned=super::request();owned.run_id="owned-occurrence".into();service.start_plan(&owned).unwrap();service.flush().unwrap();received(&mut requests).await;
    let task=service.snapshot().unwrap()["task_id"].as_str().unwrap().to_owned();assert_ne!(task,human);
    service.cancel_plan(&owned).unwrap();finished(&service).await;
    assert!(service.0.runtime.store().unwrap().tasks[&task].status==Status::Stopped);assert_eq!(service.observe_plan(&owned).unwrap().state,RunState::Stopped);
    permits.add_permits(1);server.abort();
}
