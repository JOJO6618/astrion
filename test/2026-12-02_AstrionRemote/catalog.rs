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

struct LegacyFixture {
    store: DeviceStore,
    directory: PathBuf,
}
impl LegacyFixture {
    fn new() -> Self {
        let directory =
            std::env::temp_dir().join(format!("astrion-legacy-grants-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        {
            let db = rusqlite::Connection::open(directory.join("device.sqlite3")).unwrap();
            db.execute_batch(
                "CREATE TABLE grants(source TEXT NOT NULL, relay TEXT NOT NULL, peer_key TEXT NOT NULL, share TEXT NOT NULL, PRIMARY KEY(source,relay,peer_key,share));",
            )
            .unwrap();
            for (source, relay, peer_key, share) in [
                ("legacy-source", RELAY, "key-a", "one"),
                ("legacy-source", RELAY, "key-a", "two"),
            ] {
                db.execute(
                    "INSERT INTO grants VALUES(?1,?2,?3,?4)",
                    rusqlite::params![source, relay, peer_key, share],
                )
                .unwrap();
            }
        }
        let store = DeviceStore::open(&directory).unwrap();
        Self { store, directory }
    }
}
impl Drop for LegacyFixture {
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
    let grants = reopened.grants().unwrap();
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0].device_name, "Computer A");
    assert_eq!(grants[0].workspace_name, "one");
    assert!(catalog.revoke_grant(&reopened, &grants[0].id).unwrap());
    assert!(!catalog.revoke_grant(&reopened, &grants[0].id).unwrap());
    assert!(reopened.grants().unwrap().is_empty());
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
fn legacy_grants_without_labels_migrate_and_revoke_one_at_a_time() {
    let f = LegacyFixture::new();
    let grants = f.store.grants().unwrap();
    assert_eq!(grants.len(), 2);
    assert!(grants.iter().all(|grant| grant.source == "legacy-source"));
    assert!(grants.iter().all(|grant| grant.device_name == "key-a"));
    assert_eq!(
        grants
            .iter()
            .map(|grant| grant.workspace_name.as_str())
            .collect::<Vec<_>>(),
        ["one", "two"]
    );
    let original_ids = grants
        .iter()
        .map(|grant| grant.id.clone())
        .collect::<Vec<_>>();

    let reopened = DeviceStore::open(&f.directory).unwrap();
    let migrated = reopened.grants().unwrap();
    assert_eq!(migrated.len(), 2);
    assert_eq!(
        migrated
            .iter()
            .map(|grant| grant.id.clone())
            .collect::<Vec<_>>(),
        original_ids
    );

    let mut catalog = Catalog::default();
    let source = scope("legacy-source", "legacy-conversation");
    let targets = vec![workspace("one"), workspace("two")];
    let offers = catalog
        .list(&reopened, &source, RELAY, targets.clone())
        .unwrap();
    assert!(offers.iter().all(|offer| offer.remembered));
    for offer in &offers {
        assert!(matches!(
            catalog
                .select(&reopened, &source, RELAY, &offer.target, &targets)
                .unwrap(),
            Selection::Allowed(_)
        ));
    }

    let first = migrated
        .iter()
        .find(|grant| grant.workspace_name == "one")
        .unwrap()
        .id
        .clone();
    assert!(catalog.revoke_grant(&reopened, &first).unwrap());
    assert!(!catalog.revoke_grant(&reopened, &first).unwrap());
    let remaining = reopened.grants().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].workspace_name, "two");
    assert_eq!(remaining[0].device_name, "key-a");

    let first = offers
        .iter()
        .find(|offer| offer.workspace.name == "one")
        .unwrap();
    let second = offers
        .iter()
        .find(|offer| offer.workspace.name == "two")
        .unwrap();
    assert!(matches!(
        catalog
            .select(&reopened, &source, RELAY, &first.target, &targets)
            .unwrap(),
        Selection::Ask(_)
    ));
    assert!(matches!(
        catalog
            .select(&reopened, &source, RELAY, &second.target, &targets)
            .unwrap(),
        Selection::Allowed(_)
    ));

    assert!(catalog.revoke_grant(&reopened, &remaining[0].id).unwrap());
    assert!(reopened.grants().unwrap().is_empty());
}

#[test]
fn two_remembered_grants_are_revoked_individually_across_reopen() {
    let f = Fixture::new();
    let mut catalog = Catalog::default();
    let source = scope("local-two", "conversation-two");
    let targets = vec![workspace("one"), workspace("two")];
    let offers = catalog
        .list(&f.store, &source, RELAY, targets.clone())
        .unwrap();
    for offer in &offers {
        let req = ask(catalog
            .select(&f.store, &source, RELAY, &offer.target, &targets)
            .unwrap());
        assert!(
            catalog
                .decide(&f.store, &source, &req.id, Consent::Always, &targets)
                .unwrap()
                .is_some()
        );
    }

    let grants = f.store.grants().unwrap();
    assert_eq!(grants.len(), 2);
    let first = grants
        .iter()
        .find(|grant| grant.workspace_name == "one")
        .unwrap();
    let second = grants
        .iter()
        .find(|grant| grant.workspace_name == "two")
        .unwrap();
    assert_ne!(first.id, second.id);
    assert_eq!(first.device_name, "Computer A");
    assert_eq!(second.device_name, "Computer A");
    let first_id = first.id.clone();
    let second_id = second.id.clone();

    let reopened = DeviceStore::open(&f.directory).unwrap();
    let before = reopened.grants().unwrap();
    assert_eq!(before.len(), 2);
    assert_eq!(
        before
            .iter()
            .map(|grant| grant.id.clone())
            .collect::<Vec<_>>(),
        [first_id.clone(), second_id.clone()]
    );

    assert!(catalog.revoke_grant(&reopened, &first_id).unwrap());
    assert!(!catalog.revoke_grant(&reopened, &first_id).unwrap());
    let remaining = reopened.grants().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, second_id);
    assert_eq!(remaining[0].workspace_name, "two");

    let reopened_again = DeviceStore::open(&f.directory).unwrap();
    assert_eq!(reopened_again.grants().unwrap().len(), 1);
    let offers = catalog
        .list(&reopened_again, &source, RELAY, targets.clone())
        .unwrap();
    let first_offer = offers
        .iter()
        .find(|offer| offer.workspace.name == "one")
        .unwrap();
    let second_offer = offers
        .iter()
        .find(|offer| offer.workspace.name == "two")
        .unwrap();
    assert!(!first_offer.remembered);
    assert!(second_offer.remembered);
    assert!(matches!(
        catalog
            .select(
                &reopened_again,
                &source,
                RELAY,
                &first_offer.target,
                &targets
            )
            .unwrap(),
        Selection::Ask(_)
    ));
    assert!(matches!(
        catalog
            .select(
                &reopened_again,
                &source,
                RELAY,
                &second_offer.target,
                &targets
            )
            .unwrap(),
        Selection::Allowed(_)
    ));

    assert!(catalog.revoke_grant(&reopened_again, &second_id).unwrap());
    assert!(!catalog.revoke_grant(&reopened_again, &second_id).unwrap());
    assert!(reopened_again.grants().unwrap().is_empty());
    let offers = catalog
        .list(&reopened_again, &source, RELAY, targets)
        .unwrap();
    assert!(offers.iter().all(|offer| !offer.remembered));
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

#[test]
fn revocation_invalidates_outstanding_consent_in_another_conversation() {
    let f = Fixture::new();
    let mut catalog = Catalog::default();
    let targets = vec![workspace("shared")];
    let mut request = |conversation| {
        let scope = scope("local-a", conversation);
        let offers = catalog
            .list(&f.store, &scope, RELAY, targets.clone())
            .unwrap();
        ask(catalog
            .select(&f.store, &scope, RELAY, &offers[0].target, &targets)
            .unwrap())
    };
    let first = request("first");
    let second = request("second");
    catalog
        .decide(&f.store, &first.scope, &first.id, Consent::Always, &targets)
        .unwrap();
    let id = f.store.grants().unwrap().pop().unwrap().id;
    assert!(catalog.revoke_grant(&f.store, &id).unwrap());
    assert!(
        catalog
            .decide(
                &f.store,
                &second.scope,
                &second.id,
                Consent::Always,
                &targets
            )
            .is_err()
    );
    assert!(f.store.grants().unwrap().is_empty());
}
