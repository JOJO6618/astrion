use super::*;
use std::fs;

#[test]
fn video_first_upload_creates_only_the_media_store() {
    let root = std::env::temp_dir()
        .canonicalize()
        .unwrap()
        .join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&root).unwrap();
    let bytes = b"\0\0\0\x10ftypisom\0\0\0\0";
    let reference = save(&root, bytes, inspect(bytes).unwrap()).unwrap();
    let id = reference["media_id"].as_str().unwrap();
    assert_eq!(
        BlobStore::open(&root)
            .unwrap()
            .registered_bytes(id)
            .unwrap(),
        bytes
    );
    assert_eq!(fs::read_dir(root.join("conversations")).unwrap().count(), 1);
    fs::remove_dir_all(root).unwrap();
}
