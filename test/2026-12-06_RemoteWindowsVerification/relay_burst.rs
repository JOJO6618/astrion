use super::*;

#[tokio::test]
async fn workspace_verification_burst_has_pair_capacity_and_bounded_heartbeats() {
    let (app, invite) = new_relay();
    let admin = session_cookie(&signup(&app, "admin", Some(&invite)).await, "signup");
    let (source, source_token) = pair_device(&app, &admin, "controller", "host").await;
    let (other, other_token) = pair_device(&app, &admin, "other-controller", "host").await;
    let (target, target_token) = pair_device(&app, &admin, "project", "host").await;
    let share = "11111111-1111-4111-8111-111111111111";
    let shares = json!([{"id":share,"name":"project"}]);
    let revoked_share = "22222222-2222-4222-8222-222222222222";
    let offered = json!([{"id":share,"name":"project"},{"id":revoked_share,"name":"temporary"}]);
    expect_status(&heartbeat_with_shares(&app, &target_token, offered).await, 200, "publish");
    let mut waiting = Vec::new();
    let nonces = (0..32).map(|_| uuid::Uuid::new_v4().to_string()).collect::<Vec<_>>();
    for nonce in &nonces {
        let call = Call::post("/device/workspace/verify", Some(json!({
            "source":source,"device":target,"share":share,"nonce":nonce
        }))).bearer(&source_token).origin(None);
        let relay = app.clone();
        waiting.push(tokio::spawn(async move { send(&relay, call).await }));
    }
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(waiting.iter().all(|task| !task.is_finished()), "first 32 verifies must wait, not receive 429");
    let overflow = tokio::time::timeout(std::time::Duration::from_secs(2), send(&app,
        Call::post("/device/workspace/verify", Some(json!({"source":source,"device":target,"share":share,
            "nonce":uuid::Uuid::new_v4().to_string()}))).bearer(&source_token).origin(None))).await.unwrap();
    expect_status(&overflow, 429, "pair quota is enforced");
    assert_eq!(overflow.header("retry-after"), Some("1"));
    assert_eq!(overflow.header("x-astrion-rejection"), Some("workspace-pre-admission"));
    let duplicate = send(&app, Call::post("/device/workspace/verify", Some(json!({
        "source":source,"device":target,"share":share,"nonce":nonces[0]
    }))).bearer(&source_token).origin(None)).await;
    expect_status(&duplicate, 409, "admitted nonce must not be retried");
    assert_eq!(duplicate.header("x-astrion-rejection"), None);
    let relay = app.clone();
    let revoked_call = Call::post("/device/workspace/verify", Some(json!({
        "source":other,"device":target,"share":revoked_share,"nonce":uuid::Uuid::new_v4().to_string()
    }))).bearer(&other_token).origin(None);
    let revoked = tokio::spawn(async move { send(&relay, revoked_call).await });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!revoked.is_finished(), "tail request was admitted before withdrawal");
    let full = heartbeat_with_shares(&app, &target_token, shares.clone()).await;
    expect_status(&full, 200, "withdraw temporary share with a full first batch");
    assert_eq!(full.json()["verify"].as_array().unwrap().len(), 8);
    let rejected = tokio::time::timeout(std::time::Duration::from_secs(2), revoked).await.unwrap().unwrap();
    expect_status(&rejected, 403, "revoked tail is cleared despite eight earlier valid requests");
    let relay = app.clone();
    let call = Call::post("/device/workspace/verify", Some(json!({"source":other,"device":target,"share":share,
        "nonce":uuid::Uuid::new_v4().to_string()}))).bearer(&other_token).origin(None);
    waiting.push(tokio::spawn(async move { send(&relay, call).await }));
    tokio::task::yield_now().await;
    let mut processed = 0;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while processed < 33 {
            let tick = heartbeat_with_shares(&app, &target_token, shares.clone()).await;
            expect_status(&tick, 200, "heartbeat");
            let challenges = tick.json()["verify"].as_array().cloned().unwrap_or_default();
            assert!(challenges.len() <= 8, "heartbeat stays within receiver budget");
            for challenge in challenges {
                let proof = json!({"nonce":challenge["nonce"],"public_key":"A".repeat(43),"signature":"A".repeat(86)});
                let result = send(&app, Call::post("/device/workspace/proof", Some(proof)).bearer(&target_token).origin(None)).await;
                expect_status(&result, 200, "proof accepted");
                processed += 1;
            }
            tokio::task::yield_now().await;
        }
    }).await.unwrap();
    for task in waiting { expect_status(&task.await.unwrap(), 200, "admitted verify completes"); }
}
