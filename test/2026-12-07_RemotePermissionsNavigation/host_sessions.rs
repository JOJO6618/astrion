use super::*;

fn session(authenticated: bool, expires: Option<Instant>) -> Session {
    Session {
        csrf: "csrf".into(),
        authenticated: authenticated.then(|| Authenticated {
            generation: "generation".into(), password_enabled: true,
            browser: BrowserSession::new(),
        }),
        expires, source: None,
    }
}

#[test]
fn authenticated_use_renews_thirty_day_idle_deadline() {
    assert_eq!(WEB_SESSION_LIFETIME.as_secs(), 2_592_000);
    let now = Instant::now();
    let mut sessions = Sessions::default();
    sessions.sessions.insert("user".into(), session(true, Some(now + Duration::from_secs(60))));
    assert!(sessions.get("user").unwrap().persistent());
    let renewed = sessions.sessions["user"].expires.unwrap();
    assert!(renewed >= now + WEB_SESSION_LIFETIME);
    assert!(renewed < now + WEB_SESSION_LIFETIME + Duration::from_secs(2));
}

#[test]
fn expired_login_cannot_be_revived_and_challenges_do_not_slide() {
    let now = Instant::now();
    let mut sessions = Sessions::default();
    let expired = session(true, Some(now));
    assert!(expired.is_expired(now));
    sessions.sessions.insert("expired".into(), expired);
    assert!(sessions.get("expired").is_none());
    assert!(!sessions.sessions.contains_key("expired"));
    let deadline = now + CHALLENGE_LIFETIME;
    sessions.sessions.insert("challenge".into(), session(false, Some(deadline)));
    assert!(sessions.get("challenge").is_some());
    assert_eq!(sessions.sessions["challenge"].expires, Some(deadline));
    sessions.sessions.insert("desktop".into(), session(true, None));
    assert!(sessions.get("desktop").is_some());
    assert!(sessions.sessions["desktop"].expires.is_none());
    sessions.remove(Some("desktop"));
    assert!(sessions.get("desktop").is_none());
}
