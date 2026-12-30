use super::*;
use std::path::PathBuf;

struct TestDir(PathBuf);
impl TestDir {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("astrion-vault-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn db(&self) -> PathBuf {
        self.0.join("vault.sqlite3")
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn request(v: &mut Vault, data: Value) -> Value {
    v.execute(serde_json::from_value(data).unwrap())
}

#[test]
fn encrypted_persistence_wrong_key_and_origin_isolation() {
    let dir = TestDir::new();
    let path = dir.db();
    let key = [42u8; 32];
    let mut v = Vault::open(&path, &key).unwrap();
    let saved = request(
        &mut v,
        json!({"action":"save","origin":"https://example.com","username":"person-unique-value","password":"secret-unique-value"}),
    );
    assert_eq!(saved["success"], true);
    let id = saved["records"][0]["id"].as_str().unwrap().to_owned();
    assert!(
        !request(&mut v, json!({"action":"list"}))
            .to_string()
            .contains("secret-unique-value")
    );
    assert_eq!(
        request(
            &mut v,
            json!({"action":"matches","origin":"https://other.example"})
        )["records"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        request(
            &mut v,
            json!({"action":"fill","origin":"https://other.example","id":id})
        )["success"],
        false
    );
    assert_eq!(
        request(
            &mut v,
            json!({"action":"fill","origin":"https://example.com","id":id})
        )["account"]["password"],
        "secret-unique-value"
    );
    assert_eq!(
        request(
            &mut v,
            json!({"action":"fill","origin":"https://example.com/path","id":id})
        )["success"],
        false
    );
    drop(v);
    let before = fs::read(&path).unwrap();
    assert!(
        !before
            .windows(b"secret-unique-value".len())
            .any(|w| w == b"secret-unique-value")
    );
    assert!(
        !before
            .windows(b"person-unique-value".len())
            .any(|w| w == b"person-unique-value")
    );
    assert!(Vault::open(&path, &[43u8; 32]).is_err());
    assert_eq!(before, fs::read(&path).unwrap());
    let mut v = Vault::open(&path, &key).unwrap();
    assert_eq!(
        request(
            &mut v,
            json!({"action":"fill","origin":"https://example.com","id":id})
        )["account"]["password"],
        "secret-unique-value"
    );
}

#[test]
fn conflicts_settings_and_corruption() {
    let dir = TestDir::new();
    let path = dir.db();
    let key = [9u8; 32];
    let mut v = Vault::open(&path, &key).unwrap();
    let saved = request(
        &mut v,
        json!({"action":"save","origin":"https://example.com","username":"u","password":"p"}),
    );
    let id = saved["records"][0]["id"].as_str().unwrap().to_owned();
    let version = saved["records"][0]["updatedAt"].as_u64().unwrap();
    assert_eq!(
        request(
            &mut v,
            json!({"action":"remove","id":id,"expectedUpdatedAt":version+1})
        )["code"],
        "CONFLICT"
    );
    assert_eq!(
        request(
            &mut v,
            json!({"action":"save","id":id,"origin":"https://example.com","username":"u","password":"new","expectedUpdatedAt":version+1})
        )["code"],
        "CONFLICT"
    );
    assert_eq!(
        request(
            &mut v,
            json!({"action":"settings","settings":{"save":false,"autofill":false}})
        )["success"],
        true
    );
    drop(v);
    let mut v = Vault::open(&path, &key).unwrap();
    assert_eq!(
        request(&mut v, json!({"action":"settings"}))["settings"]["save"],
        false
    );
    assert_eq!(
        request(
            &mut v,
            json!({"action":"remove","id":id,"expectedUpdatedAt":version})
        )["success"],
        true
    );
    v.conn
        .execute("UPDATE vault SET payload = zeroblob(length(payload))", [])
        .unwrap();
    drop(v);
    let before = fs::read(&path).unwrap();
    assert!(Vault::open(&path, &key).is_err());
    assert_eq!(before, fs::read(&path).unwrap());
}

#[test]
fn missing_database_is_not_recreated_after_initialization() {
    let dir = TestDir::new();
    let path = dir.db();
    let key = [17u8; 32];
    let vault = Vault::open(&path, &key).unwrap();
    drop(vault);
    let marker = path.with_extension("initialized");
    assert!(marker.is_file());
    fs::remove_file(&path).unwrap();
    assert!(Vault::open(&path, &key).is_err());
    assert!(!path.exists());
    assert!(marker.is_file());
}

#[test]
fn missing_marker_does_not_reinitialize_existing_database() {
    let dir = TestDir::new();
    let path = dir.db();
    let key = [19u8; 32];
    let vault = Vault::open(&path, &key).unwrap();
    drop(vault);
    let before = fs::read(&path).unwrap();
    fs::remove_file(path.with_extension("initialized")).unwrap();
    assert!(Vault::open(&path, &key).is_err());
    assert_eq!(before, fs::read(&path).unwrap());
}

#[cfg(target_os = "linux")]
#[test]
fn second_instance_is_rejected() {
    let dir = TestDir::new();
    let path = dir.db();
    let key = [1u8; 32];
    let first = Vault::open(&path, &key).unwrap();
    assert!(Vault::open(&path, &key).is_err());
    drop(first);
    assert!(Vault::open(&path, &key).is_ok());
}
