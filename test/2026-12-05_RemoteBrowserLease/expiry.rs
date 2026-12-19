use super::*;

#[test]
fn remote_file_url_uses_registered_root_and_preserves_file_boundaries() {
    let base = std::env::temp_dir().join(format!("astrion-browser-file-{}", Uuid::new_v4()));
    let workspace = base.join("share");
    let data = workspace.join("private-data");
    std::fs::create_dir_all(&data).unwrap();
    let root = workspace.canonicalize().unwrap();
    std::fs::write(root.join("shared page.html"), "fixture").unwrap();
    std::fs::write(data.join("private.html"), "private").unwrap();
    std::fs::write(base.join("outside.html"), "outside").unwrap();
    let url = |path: PathBuf| reqwest::Url::from_file_path(path).unwrap().to_string();
    let allowed = url(path_spelling(&root).join("shared page.html")) + "#heading";
    assert_eq!(browser_file(&root, &data, &allowed, false).unwrap(), allowed);
    assert!(browser_file(&root, &data, &url(data.join("private.html")), false).is_err());
    assert!(browser_file(&root, &data, &url(base.join("outside.html")), false).is_err());
    std::fs::remove_dir_all(base).unwrap();
}

fn session(now: Instant) -> Session {
    Session {
        last_contact: now,
        paused_at: None,
        files: HashSet::new(),
        assets: None,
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
