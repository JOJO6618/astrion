use super::{Fixture, now};
use serde_json::json;
use std::time::Duration;
use tokio::time::{sleep, timeout};

#[tokio::test(start_paused = true)]
async fn dream_polls_again_after_busy_start_and_stops_promptly() {
    let fixture = Fixture::new();
    let dream = fixture.dream();
    dream
        .configure(&json!({"enabled": true, "initial_lookback_days": 0}))
        .unwrap();
    let asta = fixture.data.join("asta");
    std::fs::create_dir_all(&asta).unwrap();
    let set_activity = |at: f64| {
        std::fs::write(
            asta.join("state.json"),
            json!({"last_activity": at}).to_string(),
        )
        .unwrap();
    };
    set_activity(now());
    let (stop, receiver) = tokio::sync::watch::channel(false);
    let service = dream.clone();
    let runner = tokio::spawn(async move { service.run(receiver).await });

    // Tokio advances the timer only when all runnable tasks have yielded.
    // Asta's activity timestamps use wall time, independent of the paused clock.
    sleep(Duration::from_secs(1)).await;
    assert!(dream.state().unwrap().last_night.is_none());
    set_activity(now() - 601.0);
    sleep(Duration::from_secs(10)).await;
    assert!(
        dream.state().unwrap().last_night.is_some(),
        "missed idle retry"
    );

    stop.send(true).unwrap();
    timeout(Duration::from_secs(1), runner)
        .await
        .unwrap()
        .unwrap();
    assert!(dream.0.cancel.lock().unwrap().is_cancelled());
}
