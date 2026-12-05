use super::*;
use crate::identity::{DeviceInfo, DeviceStore, new_key};
use crate::private_read::ReadCipher;
use serde_json::json;
use std::path::PathBuf;

#[test]
fn proof_is_bound_to_both_devices_relay_share_and_nonce() {
    let relay = "https://relay.example.test";
    let id = || Uuid::new_v4().simple().to_string();
    let challenge = Challenge {
        read: None,
        source: id(),
        device: id(),
        share: id(),
        nonce: id(),
    };
    let key = pair(&new_key().unwrap()).unwrap();
    let pin = fingerprint(key.public_key().as_ref());
    let mut proof = Proof {
        read: None,
        nonce: challenge.nonce.clone(),
        public_key: URL_SAFE_NO_PAD.encode(key.public_key().as_ref()),
        signature: URL_SAFE_NO_PAD.encode(key.sign(&challenge.message(relay).unwrap()).as_ref()),
    };
    challenge.verify(relay, &pin, &proof).unwrap();
    assert!(
        challenge
            .verify("https://other.example.test", &pin, &proof)
            .is_err()
    );
    assert!(challenge.verify(relay, "another-key", &proof).is_err());
    for changed in [
        Challenge {
            source: id(),
            ..challenge.clone()
        },
        Challenge {
            device: id(),
            ..challenge.clone()
        },
        Challenge {
            share: id(),
            ..challenge.clone()
        },
        Challenge {
            nonce: id(),
            ..challenge.clone()
        },
    ] {
        assert!(changed.verify(relay, &pin, &proof).is_err());
    }
    proof.signature = URL_SAFE_NO_PAD.encode([0; 64]);
    assert!(challenge.verify(relay, &pin, &proof).is_err());
}

const READ_RELAY: &str = "https://relay.example.test";

struct ReadFixture {
    a: DeviceStore,
    b: DeviceStore,
    a_info: DeviceInfo,
    b_info: DeviceInfo,
    a_public: String,
    b_public: String,
    a_dir: PathBuf,
    b_dir: PathBuf,
}

impl ReadFixture {
    fn new() -> Self {
        let directory = |suffix: &str| {
            std::env::temp_dir().join(format!("astrion-private-read-{suffix}-{}", Uuid::new_v4()))
        };
        let a_dir = directory("a");
        let b_dir = directory("b");
        let a = DeviceStore::open(&a_dir).unwrap();
        let b = DeviceStore::open(&b_dir).unwrap();
        let a_secret = new_key().unwrap();
        let b_secret = new_key().unwrap();
        let a_public = URL_SAFE_NO_PAD.encode(pair(&a_secret).unwrap().public_key().as_ref());
        let b_public = URL_SAFE_NO_PAD.encode(pair(&b_secret).unwrap().public_key().as_ref());
        a.save_binding(
            READ_RELAY,
            &Uuid::new_v4().simple().to_string(),
            "Reader A",
            "host",
            &a_secret,
        )
        .unwrap();
        b.save_binding(
            READ_RELAY,
            &Uuid::new_v4().simple().to_string(),
            "Reader B",
            "host",
            &b_secret,
        )
        .unwrap();
        let a_info = a.info().unwrap().unwrap();
        let b_info = b.info().unwrap().unwrap();
        Self {
            a,
            b,
            a_info,
            b_info,
            a_public,
            b_public,
            a_dir,
            b_dir,
        }
    }

    fn challenge(&self) -> Challenge {
        Challenge {
            read: None,
            source: self.a_info.id.clone(),
            device: self.b_info.id.clone(),
            share: Uuid::new_v4().simple().to_string(),
            nonce: Uuid::new_v4().simple().to_string(),
        }
    }

    fn outbound(&self) -> ReadCipher {
        self.a.read_cipher(&self.a_info, &self.b_public).unwrap()
    }

    fn inbound(&self) -> ReadCipher {
        self.b.read_cipher(&self.b_info, &self.a_public).unwrap()
    }
}

impl Drop for ReadFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.a_dir);
        let _ = std::fs::remove_dir_all(&self.b_dir);
    }
}

fn flip_first_byte(encoded: &str) -> String {
    let mut bytes = URL_SAFE_NO_PAD.decode(encoded).unwrap();
    bytes[0] ^= 0x01;
    URL_SAFE_NO_PAD.encode(bytes)
}

fn assert_ciphertext_hides(sealed: &crate::private_read::SealedRead, needles: &[&str]) {
    for needle in needles {
        assert!(
            !sealed.ciphertext.contains(needle),
            "ciphertext leaked {needle:?}"
        );
        let raw = URL_SAFE_NO_PAD.decode(&sealed.ciphertext).unwrap();
        assert!(
            !raw.windows(needle.len())
                .any(|window| window == needle.as_bytes()),
            "decoded ciphertext leaked {needle:?}"
        );
    }
}

#[test]
fn encrypted_read_round_trip_hides_filename_and_markers() {
    let fixture = ReadFixture::new();
    let challenge = fixture.challenge();
    let filename = "private-notes.txt";
    let marker = "PRIVATE-READ-MARKER-7e3c1a90";
    let value = json!({
        "path": filename,
        "content": format!("{filename}\n{marker}\nprivate request")
    });
    let sealed = fixture
        .outbound()
        .seal(READ_RELAY, &challenge, false, &value)
        .unwrap();
    assert_eq!(sealed.sender, fixture.a_public);
    assert_ciphertext_hides(&sealed, &["astrion.workspace.text.v1", filename, marker]);
    assert_eq!(
        fixture
            .inbound()
            .open(READ_RELAY, &challenge, false, &sealed)
            .unwrap(),
        value
    );

    let reply_marker = "PRIVATE-REPLY-MARKER-4b8d2f61";
    let reply_value = json!({"content": format!("{reply_marker}\nprivate reply")});
    let reply = fixture
        .inbound()
        .seal(READ_RELAY, &challenge, true, &reply_value)
        .unwrap();
    assert_eq!(reply.sender, fixture.b_public);
    assert_ciphertext_hides(&reply, &["astrion.workspace.text.v1", reply_marker]);
    assert_eq!(
        fixture
            .outbound()
            .open(READ_RELAY, &challenge, true, &reply)
            .unwrap(),
        reply_value
    );
}

#[test]
fn encrypted_read_rejects_tampered_nonce_ciphertext_and_sender() {
    let fixture = ReadFixture::new();
    let challenge = fixture.challenge();
    let value = json!({"content": "tamper target"});
    let sealed = fixture
        .outbound()
        .seal(READ_RELAY, &challenge, false, &value)
        .unwrap();
    let inbound = fixture.inbound();
    assert!(inbound.open(READ_RELAY, &challenge, false, &sealed).is_ok());

    let mut tampered_ciphertext = sealed.clone();
    tampered_ciphertext.ciphertext = flip_first_byte(&tampered_ciphertext.ciphertext);
    assert!(
        inbound
            .open(READ_RELAY, &challenge, false, &tampered_ciphertext)
            .is_err()
    );

    let mut tampered_nonce = sealed.clone();
    tampered_nonce.nonce = flip_first_byte(&tampered_nonce.nonce);
    assert!(
        inbound
            .open(READ_RELAY, &challenge, false, &tampered_nonce)
            .is_err()
    );

    let mut wrong_sender = sealed.clone();
    wrong_sender.sender = fixture.b_public.clone();
    assert!(
        inbound
            .open(READ_RELAY, &challenge, false, &wrong_sender)
            .is_err()
    );

    let mut truncated = sealed.clone();
    truncated.ciphertext = URL_SAFE_NO_PAD.encode([0u8; 8]);
    assert!(
        inbound
            .open(READ_RELAY, &challenge, false, &truncated)
            .is_err()
    );
}

#[test]
fn encrypted_read_rejects_wrong_private_key_and_wrong_peer_key() {
    let fixture = ReadFixture::new();
    let challenge = fixture.challenge();
    let value = json!({"content": "wrong key target"});
    let sealed = fixture
        .outbound()
        .seal(READ_RELAY, &challenge, false, &value)
        .unwrap();

    let c_dir = std::env::temp_dir().join(format!("astrion-private-read-c-{}", Uuid::new_v4()));
    let c = DeviceStore::open(&c_dir).unwrap();
    let c_secret = new_key().unwrap();
    let c_public = URL_SAFE_NO_PAD.encode(pair(&c_secret).unwrap().public_key().as_ref());
    c.save_binding(
        READ_RELAY,
        &Uuid::new_v4().simple().to_string(),
        "Reader C",
        "host",
        &c_secret,
    )
    .unwrap();
    let c_info = c.info().unwrap().unwrap();
    let wrong_private = c.read_cipher(&c_info, &fixture.a_public).unwrap();
    assert!(
        wrong_private
            .open(READ_RELAY, &challenge, false, &sealed)
            .is_err()
    );

    let wrong_peer = fixture.b.read_cipher(&fixture.b_info, &c_public).unwrap();
    assert!(
        wrong_peer
            .open(READ_RELAY, &challenge, false, &sealed)
            .is_err()
    );

    drop(c);
    let _ = std::fs::remove_dir_all(&c_dir);
}

#[test]
fn encrypted_read_rejects_different_request_and_reply_direction() {
    let fixture = ReadFixture::new();
    let challenge = fixture.challenge();
    let request_value = json!({"content": "bound request"});
    let sealed = fixture
        .outbound()
        .seal(READ_RELAY, &challenge, false, &request_value)
        .unwrap();
    let inbound = fixture.inbound();
    assert!(inbound.open(READ_RELAY, &challenge, false, &sealed).is_ok());

    let other = || Uuid::new_v4().simple().to_string();
    for changed in [
        Challenge {
            source: other(),
            ..challenge.clone()
        },
        Challenge {
            device: other(),
            ..challenge.clone()
        },
        Challenge {
            share: other(),
            ..challenge.clone()
        },
        Challenge {
            nonce: other(),
            ..challenge.clone()
        },
    ] {
        assert!(
            inbound.open(READ_RELAY, &changed, false, &sealed).is_err(),
            "a changed challenge field must reject the sealed read"
        );
    }
    assert!(
        inbound
            .open("https://other.example.test", &challenge, false, &sealed)
            .is_err()
    );
    assert!(
        inbound.open(READ_RELAY, &challenge, true, &sealed).is_err(),
        "a request must not open as a reply"
    );

    let reply_value = json!({"content": "bound reply"});
    let reply = inbound
        .seal(READ_RELAY, &challenge, true, &reply_value)
        .unwrap();
    let outbound = fixture.outbound();
    assert!(
        outbound
            .open(READ_RELAY, &challenge, false, &reply)
            .is_err(),
        "a reply must not open as a request"
    );
    assert_eq!(
        outbound.open(READ_RELAY, &challenge, true, &reply).unwrap(),
        reply_value
    );
}
