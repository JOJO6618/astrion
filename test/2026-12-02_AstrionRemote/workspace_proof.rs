use super::*;
use crate::identity::new_key;

#[test]
fn proof_is_bound_to_both_devices_relay_share_and_nonce() {
    let relay = "https://relay.example.test";
    let id = || Uuid::new_v4().simple().to_string();
    let challenge = Challenge {
        source: id(),
        device: id(),
        share: id(),
        nonce: id(),
    };
    let key = pair(&new_key().unwrap()).unwrap();
    let pin = fingerprint(key.public_key().as_ref());
    let mut proof = Proof {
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
