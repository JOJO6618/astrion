use super::*;
use crate::runtime::asta::{tests::Fixture,state};

#[test]
fn asta_notification_outbox_leases_acknowledges_and_survives_restart(){
    let fixture=Fixture::new();let root=fixture.data.join("asta");
    let timeline=Timeline::open(&root).unwrap();
    timeline.put_with_notification("sent",json!({"role":"assistant","type":"text","status":"sent","text":"Visible reply"}),true).unwrap();
    timeline.put("stream",json!({"status":"streaming","text":"Fragment"})).unwrap();timeline.close_streams(None).unwrap();
    let first=timeline.claim_notifications("Current name").unwrap();let row=&first["data"][0];
    assert_eq!(first["data"].as_array().unwrap().len(),1);assert_eq!(row["body"],"Visible reply");assert_eq!(row["title"],"Current name");
    assert!(timeline.claim_notifications("Current name").unwrap()["data"].as_array().unwrap().is_empty());
    assert_eq!(timeline.ack_notification("sent","wrong",None).unwrap()["acknowledged"],false);
    drop(timeline);let reopened=Timeline::open(&root).unwrap();
    assert_eq!(reopened.ack_notification("sent",row["token"].as_str().unwrap(),None).unwrap()["acknowledged"],true);
    reopened.put_with_notification("sent",json!({"type":"text","status":"sent","text":"Visible reply"}),true).unwrap();
    assert!(reopened.claim_notifications("name").unwrap()["data"].as_array().unwrap().is_empty());
    reopened.put_with_notification("pending",json!({"type":"card","card":{"type":"ask_user","question":"Choose"}}),true).unwrap();
    drop(reopened);let reopened=Timeline::open(&root).unwrap();assert_eq!(reopened.claim_notifications("name").unwrap()["data"][0]["body"],"Choose");
    reopened.clear_notifications().unwrap();assert!(reopened.claim_notifications("name").unwrap()["data"].as_array().unwrap().is_empty());
}

#[test]
fn asta_notifications_disable_clears_pending_without_replaying_disabled_messages(){
    let fixture=Fixture::new();
    state::save(&fixture.root.join("config/custom_models.json"),&json!({"models":[{"model_name":"fixture","model_id":"fixture","url":"http://127.0.0.1:1","apikey":"synthetic"}]})).unwrap();
    let service=fixture.service(crate::runtime::Runtime::open(&fixture.data).unwrap());
    service.configure(&json!({"enabled":true,"model":"fixture","notifications":true})).unwrap();
    service.0.timeline.put_with_notification("pending",json!({"type":"text","text":"before disable"}),true).unwrap();
    service.configure(&json!({"notifications":false})).unwrap();
    assert_eq!(service.claim_notifications().unwrap()["enabled"],false);
    service.configure(&json!({"notifications":true})).unwrap();
    assert!(service.claim_notifications().unwrap()["data"].as_array().unwrap().is_empty());
}
