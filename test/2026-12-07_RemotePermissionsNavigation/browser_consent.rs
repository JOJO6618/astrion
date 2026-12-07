use super::*;

#[test]
fn remote_browser_consent_is_persistent_per_target_and_separate_from_local() {
    let base = std::env::temp_dir().join(format!("astrion-browser-consent-{}",Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let base = base.canonicalize().unwrap();
    let mut binding: Binding = serde_json::from_value(json!({
        "id":Uuid::new_v4(),"source":"source","relay":"https://relay.test","controller":"controller",
        "target":{"device":"device","fingerprint":"target-one","share":"share","device_name":"B","name":"project"},
        "public_key":"key","grant_id":null,"policy":{"allow_direct":true},
        "environment":{"execution_mode":"sandbox","network_access":"restricted"}
    })).unwrap();
    crate::knowledge::browser::remember_site(&base,"example.com").unwrap();
    let first=permission_directory(&base,&binding).unwrap();
    assert!(crate::knowledge::browser::authorized_sites(&first).unwrap().is_empty());
    crate::knowledge::browser::remember_site(&first,"remote.example").unwrap();
    binding.id=Uuid::new_v4().to_string();
    assert_eq!(permission_directory(&base,&binding).unwrap(),first);
    assert_eq!(crate::knowledge::browser::authorized_sites(&first).unwrap(),vec!["remote.example"]);
    binding.target.fingerprint="target-two".into();
    let other=permission_directory(&base,&binding).unwrap();
    assert_ne!(first,other);
    assert!(crate::knowledge::browser::authorized_sites(&other).unwrap().is_empty());
    assert_eq!(crate::knowledge::browser::authorized_sites(&base).unwrap(),vec!["example.com"]);
    std::fs::remove_dir_all(base).unwrap();
}
