use super::*;

fn session(now: Instant) -> Session {
    Session {
        last_contact: now,
        paused_at: None,
        files: HashSet::new(),
        job: None,
        release: None,
    }
}

#[test]
fn renewed_session_survives_browser_inactivity() {
    let opened = Instant::now();
    let mut session = session(opened);
    let much_later = opened + Duration::from_secs(60 * 60);
    session.last_contact = much_later - Duration::from_secs(20);
    assert!(!session.expired(much_later));
}

#[test]
fn loss_and_pause_have_distinct_retention_start_times() {
    let contacted = Instant::now();
    let mut session = session(contacted);
    let retained = Duration::from_secs(RETAIN_SECONDS);
    let lost_deadline = contacted + CONTACT_GRACE + retained;
    assert!(!session.expired(lost_deadline - Duration::from_millis(1)));
    assert!(session.expired(lost_deadline));

    let paused = contacted + Duration::from_secs(5);
    session.paused_at = Some(paused);
    let pause_deadline = paused + retained;
    assert!(!session.expired(pause_deadline - Duration::from_millis(1)));
    assert!(session.expired(pause_deadline));
}
