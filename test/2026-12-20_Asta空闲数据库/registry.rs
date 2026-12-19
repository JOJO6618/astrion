use super::registry::Registry;
use std::{fs, path::PathBuf};

struct Root(PathBuf);

impl Root {
    fn new() -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../test/2026-12-20_Asta空闲数据库")
            .join(format!("run-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn registry_keeps_read_and_write_handles_separate_and_does_not_create_on_read() {
    let root = Root::new();
    let registry = Registry::new(root.0.clone());
    assert!(registry.connect(false).unwrap().is_none());
    assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    let writer = registry.connect(true).unwrap().unwrap();
    writer
        .execute_batch("CREATE TEMP TABLE writer_marker(id)")
        .unwrap();
    drop(writer);
    let reader = registry.connect(false).unwrap().unwrap();
    reader
        .execute_batch("CREATE TEMP TABLE reader_marker(id)")
        .unwrap();
    assert!(
        reader
            .execute_batch("CREATE TABLE main.forbidden(id)")
            .is_err()
    );
    drop(reader);
    let shm = root.0.join("sub_agents.sqlite3-shm");
    let stamp = fs::metadata(&shm).unwrap().modified().unwrap();
    for _ in 0..100 {
        registry.parent_document("conv_test").unwrap();
    }
    assert_eq!(stamp, fs::metadata(shm).unwrap().modified().unwrap());
    let reader = registry.connect(false).unwrap().unwrap();
    reader.prepare("SELECT * FROM temp.reader_marker").unwrap();
    let writer = registry.connect(true).unwrap().unwrap();
    writer.prepare("SELECT * FROM temp.writer_marker").unwrap();
    assert_eq!(
        writer
            .query_row("PRAGMA foreign_keys", [], |row| row.get::<_, i32>(0))
            .unwrap(),
        1
    );
}

#[cfg(unix)]
#[test]
fn cached_connection_cannot_bypass_a_replaced_path() {
    let root = Root::new();
    let registry = Registry::new(root.0.clone());
    drop(registry.connect(true).unwrap().unwrap());
    drop(registry.connect(false).unwrap().unwrap());
    let path = root.0.join("sub_agents.sqlite3");
    let moved = root.0.join("previous.sqlite3");
    fs::rename(&path, &moved).unwrap();
    std::os::unix::fs::symlink(&moved, &path).unwrap();
    assert!(registry.connect(false).is_err());
    assert!(registry.connect(true).is_err());
}

#[test]
fn a_cold_read_only_registry_does_not_refresh_shared_memory_on_each_poll() {
    let root = Root::new();
    let initial = Registry::new(root.0.clone());
    initial.connect(true).unwrap().unwrap();
    drop(initial);
    let registry = Registry::new(root.0.clone());
    registry.parent_document("conv_test").unwrap();
    let shm = root.0.join("sub_agents.sqlite3-shm");
    let before = fs::metadata(&shm).unwrap().modified().unwrap();
    for _ in 0..100 {
        registry.parent_document("conv_test").unwrap();
    }
    assert_eq!(before, fs::metadata(shm).unwrap().modified().unwrap());
}
