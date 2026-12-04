use super::*;
use crate::ExecutionPolicy;
use std::path::PathBuf;

struct Fixture {
    store: DeviceStore,
    directory: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!("astrion-grants-{}", Uuid::new_v4()));
        let store = DeviceStore::open(&directory).unwrap();
        Self { store, directory }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}
fn scope(source: &str, conversation: &str) -> Scope {
    Scope {
        source: source.into(),
        conversation: conversation.into(),
        actor: "main".into(),
    }
}
fn workspace(share: &str) -> RemoteWorkspace {
    RemoteWorkspace {
        device: "device-a".into(),
        fingerprint: "key-a".into(),
        share: share.into(),
        device_name: "Computer A".into(),
        name: share.into(),
    }
}
const RELAY: &str = "https://relay.example.test";
fn ask(selection: Selection) -> Requested {
    match selection {
        Selection::Ask(req) => req,
        _ => panic!("expected a user decision"),
    }
}

#[test]
fn handle_requires_same_listing_actor_conversation_relay_and_current_target() {
    let f = Fixture::new();
    let mut catalog = Catalog::default();
    let scope = scope("source", "first");
    let available = vec![workspace("project")];
    assert!(
        catalog
            .select(&f.store, &scope, RELAY, "project", &available)
            .is_err()
    );
    let handle = catalog
        .list(&f.store, &scope, RELAY, available.clone())
        .unwrap()[0]
        .target
        .clone();
    for other in [
        Scope {
            conversation: "second".into(),
            ..scope.clone()
        },
        Scope {
            actor: "child".into(),
            ..scope.clone()
        },
    ] {
        assert!(
            catalog
                .select(&f.store, &other, RELAY, &handle, &available)
                .is_err()
        );
    }
    assert!(
        catalog
            .select(
                &f.store,
                &scope,
                "https://elsewhere.test",
                &handle,
                &available
            )
            .is_err()
    );
    assert!(
        catalog
            .select(&f.store, &scope, RELAY, &handle, &[])
            .is_err()
    );
    let mut changed = available.clone();
    changed[0].fingerprint = "replacement".into();
    assert!(
        catalog
            .select(&f.store, &scope, RELAY, &handle, &changed)
            .is_err()
    );
    catalog.lists.get_mut(&scope).unwrap().time = Instant::now() - LIST_TTL;
    assert!(
        catalog
            .select(&f.store, &scope, RELAY, &handle, &available)
            .is_err()
    );
    catalog
        .list(&f.store, &scope, RELAY, available.clone())
        .unwrap();
    assert!(
        catalog
            .select(&f.store, &scope, RELAY, &handle, &available)
            .is_err()
    );
}

#[test]
fn consent_is_bound_to_the_source_and_the_specific_listed_workspace() {
    let f = Fixture::new();
    let mut catalog = Catalog::default();
    let source = scope("local-a", "conversation-a");
    let other = scope("local-b", "conversation-b");
    let targets = vec![workspace("one"), workspace("two")];
    let offers = catalog
        .list(&f.store, &source, RELAY, targets.clone())
        .unwrap();
    let handle = &offers[0].target;
    let req = ask(catalog
        .select(&f.store, &source, RELAY, handle, &targets)
        .unwrap());
    assert!(
        catalog
            .decide(&f.store, &other, &req.id, Consent::Always, &targets)
            .is_err()
    );
    assert!(
        catalog
            .decide(&f.store, &source, &req.id, Consent::Once, &targets)
            .unwrap()
            .is_some()
    );
    assert!(
        catalog
            .decide(&f.store, &source, &req.id, Consent::Always, &targets)
            .is_err()
    );
    let req = ask(catalog
        .select(&f.store, &source, RELAY, handle, &targets)
        .unwrap());
    assert!(
        catalog
            .decide(&f.store, &source, &req.id, Consent::Always, &[])
            .is_err()
    );
    let req = ask(catalog
        .select(&f.store, &source, RELAY, handle, &targets)
        .unwrap());
    assert!(
        catalog
            .decide(&f.store, &source, &req.id, Consent::Deny, &targets)
            .unwrap()
            .is_none()
    );
    let req = ask(catalog
        .select(&f.store, &source, RELAY, handle, &targets)
        .unwrap());
    catalog
        .decide(&f.store, &source, &req.id, Consent::Always, &targets)
        .unwrap();

    let reopened = DeviceStore::open(&f.directory).unwrap();
    let saved_schema = definitions();
    assert!(matches!(
        catalog
            .select(&reopened, &source, RELAY, DISCONNECT, &[])
            .unwrap(),
        Selection::Disconnect
    ));
    assert!(
        catalog
            .select(&reopened, &source, RELAY, handle, &targets)
            .is_err()
    );
    let fresh = catalog
        .list(&reopened, &source, RELAY, targets.clone())
        .unwrap();
    assert!(matches!(
        catalog
            .select(&reopened, &source, RELAY, &fresh[0].target, &targets)
            .unwrap(),
        Selection::Allowed(_)
    ));
    assert!(matches!(
        catalog
            .select(&reopened, &source, RELAY, &fresh[1].target, &targets)
            .unwrap(),
        Selection::Ask(_)
    ));
    assert!(
        catalog
            .list(&reopened, &other, RELAY, targets.clone())
            .unwrap()
            .iter()
            .all(|offer| !offer.remembered)
    );
    reopened.clear_grants(&source.source).unwrap();
    assert!(matches!(
        catalog
            .select(&reopened, &source, RELAY, &fresh[0].target, &targets)
            .unwrap(),
        Selection::Ask(_)
    ));
    assert_eq!(definitions(), saved_schema);
    assert_eq!(
        saved_schema.map(|d| d["function"]["name"].as_str().unwrap().to_owned()),
        [LIST, CONNECT]
    );
}

#[test]
fn target_policy_defaults_off_and_persists_each_combination() {
    let f = Fixture::new();
    assert_eq!(f.store.policy().unwrap(), ExecutionPolicy::default());
    for direct in [false, true] {
        for single in [false, true] {
            let policy = ExecutionPolicy {
                allow_direct: direct,
                allow_single_full_access: single,
            };
            f.store.set_policy(policy).unwrap();
            let stored = DeviceStore::open(&f.directory).unwrap().policy().unwrap();
            assert_eq!(stored.check(true, false).is_ok(), direct);
            assert_eq!(stored.check(false, true).is_ok(), single);
            assert_eq!(stored.check(true, true).is_ok(), direct && single);
            assert!(stored.check(false, false).is_ok());
        }
    }
}

#[test]
fn relay_https_origin_accepts_bare_host_optional_port_and_root_slash() {
    let accepted = [
        ("relay.example.test", "https://relay.example.test/"),
        ("  relay.example.test  ", "https://relay.example.test/"),
        ("relay.example.test/", "https://relay.example.test/"),
        (
            "relay.example.test:8443",
            "https://relay.example.test:8443/",
        ),
        (
            "relay.example.test:8443/",
            "https://relay.example.test:8443/",
        ),
        ("https://relay.example.test", "https://relay.example.test/"),
        ("https://relay.example.test/", "https://relay.example.test/"),
        (
            "https://relay.example.test:8443",
            "https://relay.example.test:8443/",
        ),
        (
            "https://relay.example.test:8443/",
            "https://relay.example.test:8443/",
        ),
    ];
    for (input, expected) in accepted {
        let origin = crate::https_origin(input)
            .unwrap_or_else(|error| panic!("expected {input:?} to normalize: {error}"));
        assert_eq!(origin.as_str(), expected, "normalize {input:?}");
        assert_eq!(origin.scheme(), "https", "scheme for {input:?}");
        assert_eq!(origin.path(), "/", "root path for {input:?}");
        assert!(origin.query().is_none(), "no query for {input:?}");
        assert!(origin.fragment().is_none(), "no fragment for {input:?}");

        // Re-parsing the normalized value must be stable.
        let reparsed = crate::https_origin(origin.as_str()).expect("reparse normalized origin");
        assert_eq!(reparsed.as_str(), origin.as_str());
    }
}

#[test]
fn relay_https_origin_rejects_empty_invalid_ports_and_non_origins() {
    let rejected = [
        "",
        "   ",
        "relay.example.test:",
        ":8443",
        "https://",
        "relay.example.test:0",
        "https://relay.example.test:0",
        "relay.example.test:65536",
        "relay.example.test:99999",
        "relay.example.test:-1",
        "relay.example.test:abc",
        "relay.example.test:8443:1",
        "http://relay.example.test",
        "ftp://relay.example.test",
        "relay.example.test/path",
        "relay.example.test//",
        "https://relay.example.test/path",
        "https://relay.example.test//",
        "https://relay.example.test?next=1",
        "https://relay.example.test#fragment",
        "https://user@relay.example.test",
        "https://user:password@relay.example.test",
        "relay.example.test\\path",
    ];
    for input in rejected {
        assert!(
            crate::https_origin(input).is_err(),
            "expected {input:?} to be rejected"
        );
    }
}
