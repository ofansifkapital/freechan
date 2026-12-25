//! Merge-law and admission tests for the name-registry contract.
//! Drives the pure `apply_delta` algebra.

use ed25519_dalek::{Signature, Signer, SigningKey};
use freechan_name_registry::{
    apply_delta, valid_name, ClaimName, RegistryDelta, RegistryState, MAX_NAME_LEN,
};

fn key(seed: u64) -> SigningKey {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&seed.to_le_bytes());
    SigningKey::from_bytes(&b)
}

fn claim(signer: &SigningKey, name: &str, ts: i64) -> ClaimName {
    let author = signer.verifying_key().to_bytes();
    let mut body = Vec::new();
    body.extend_from_slice(b"freechan:claimname:v1:");
    body.extend_from_slice(&author);
    body.extend_from_slice(name.as_bytes());
    body.extend_from_slice(&ts.to_le_bytes());
    ClaimName {
        author,
        name: name.to_string(),
        ts,
        signature: signer.sign(&body),
    }
}

fn admin_key() -> SigningKey {
    key(0xAD01)
}

fn signed_remove(admin: &SigningKey, vk: &[u8; 32]) -> freechan_name_registry::RemoveName {
    let mut body = Vec::new();
    body.extend_from_slice(b"freechan:removename:v1:");
    body.extend_from_slice(vk);
    freechan_name_registry::RemoveName {
        author_vk: *vk,
        signature: admin.sign(&body),
    }
}

#[test]
fn valid_names_accept_reject() {
    assert!(valid_name("alice"));
    assert!(valid_name("a_1"));
    assert!(valid_name("012345678901234567890123")); // 24
    assert!(!valid_name("0123456789012345678901234")); // 25
    assert!(!valid_name(""));
    assert!(!valid_name("Alice")); // uppercase
    assert!(!valid_name("a-b")); // dash
    assert!(!valid_name("unicode-non-ascii-ü"));
    assert_eq!(MAX_NAME_LEN, 24);
}

#[test]
fn claim_admits_and_stores() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let alice = key(0xA11CE);
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "alice", 100)),
    )
    .expect("first claim admitted");
    assert_eq!(st.claims.len(), 1);
    assert_eq!(
        st.holder_of("alice"),
        Some(alice.verifying_key().to_bytes())
    );
}

#[test]
fn charset_and_length_rejected() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let alice = key(0xA11CE);
    assert!(apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "Alice!", 1))
    )
    .is_err());
    assert!(st.claims.is_empty());
}

#[test]
fn second_key_same_name_rejected() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "alice", 100)),
    )
    .unwrap();
    let err = apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&bob, "alice", 101)),
    )
    .unwrap_err();
    assert!(err.contains("already claimed by another"));
    assert_eq!(st.claims.len(), 1);
}

#[test]
fn immutable_once_claimed_same_key_rejected() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let alice = key(0xA11CE);
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "alice", 100)),
    )
    .unwrap();
    // same key, DIFFERENT name ⇒ reject (immutable once claimed)
    let err = apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "bob", 101)),
    )
    .unwrap_err();
    assert!(err.contains("immutable once claimed"));
    assert_eq!(st.claims[&alice.verifying_key().to_bytes()].name, "alice");
}

#[test]
fn idempotent_identical_reclaim() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let alice = key(0xA11CE);
    let c = claim(&alice, "alice", 100);
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(c.clone()),
    )
    .unwrap();
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(c.clone()),
    )
    .expect("identical signed claim = idempotent skip");
    assert_eq!(st.claims.len(), 1);
}

#[test]
fn tampered_signature_rejected() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let alice = key(0xA11CE);
    let mut c = claim(&alice, "alice", 100);
    let mut bad = c.signature.to_bytes();
    bad[0] ^= 0xFF;
    c.signature = Signature::from_bytes(&bad);
    assert!(apply_delta(&mut st, &admin.verifying_key(), &RegistryDelta::Claim(c)).is_err());
    assert!(st.claims.is_empty());
}

#[test]
fn remove_name_admin_only_and_frees_everything() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let admin_vk = admin.verifying_key();
    let alice = key(0xA11CE);
    let alice_vk = alice.verifying_key().to_bytes();
    apply_delta(
        &mut st,
        &admin_vk,
        &RegistryDelta::Claim(claim(&alice, "alice", 100)),
    )
    .unwrap();

    // non-admin RemoveName rejected (alice can't remove herself)
    let rogue = RegistryDelta::Remove(signed_remove(&alice, &alice_vk));
    assert!(apply_delta(&mut st, &admin_vk, &rogue).is_err());

    // admin remove: frees key AND name
    apply_delta(
        &mut st,
        &admin_vk,
        &RegistryDelta::Remove(signed_remove(&admin, &alice_vk)),
    )
    .expect("admin remove");
    assert!(st.claims.is_empty());
    assert_eq!(st.holder_of("alice"), None);

    // remove of a now-unclaimed key: idempotent no-op
    apply_delta(
        &mut st,
        &admin_vk,
        &RegistryDelta::Remove(signed_remove(&admin, &alice_vk)),
    )
    .expect("idempotent remove");

    // name and key both claimable again — a NEW first claim
    apply_delta(
        &mut st,
        &admin_vk,
        &RegistryDelta::Claim(claim(&alice, "alice", 200)),
    )
    .expect("re-claim after emergency removal");
    assert_eq!(st.claims[&alice_vk].ts, 200);
}

#[test]
fn name_uniqueness_after_remove_then_new_holder() {
    let mut st = RegistryState::default();
    let admin = admin_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    let a_vk = alice.verifying_key().to_bytes();
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "handle", 1)),
    )
    .unwrap();
    // admin emergency-removes, then bob claims the freed name — a NEW first claim
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Remove(signed_remove(&admin, &a_vk)),
    )
    .unwrap();
    apply_delta(
        &mut st,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&bob, "handle", 2)),
    )
    .expect("freed name claimable by a new key");
}

#[test]
fn order_independence_of_merge() {
    // Two claims applied in either order converge to the same state.
    let admin = admin_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    let mut ab = RegistryState::default();
    apply_delta(
        &mut ab,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "alice", 1)),
    )
    .unwrap();
    apply_delta(
        &mut ab,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&bob, "bob", 2)),
    )
    .unwrap();
    let mut ba = RegistryState::default();
    apply_delta(
        &mut ba,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&bob, "bob", 2)),
    )
    .unwrap();
    apply_delta(
        &mut ba,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&alice, "alice", 1)),
    )
    .unwrap();
    assert_eq!(ab, ba);
}

// ─── verify-merge corpus dump (real WASM boundary testing) ───────────

fn write_cbor(path: String, v: &impl serde::Serialize) {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(v, &mut buf).unwrap();
    std::fs::write(path, buf).unwrap();
}

fn dummy_cert() -> freechan_common::IssuerCert {
    freechan_common::IssuerCert {
        body: String::new(),
        signature_b64: String::new(),
    }
}

#[test]
fn dump_verify_merge_corpus() {
    let dir = "/tmp/wp3-corpus";
    std::fs::create_dir_all(dir).unwrap();
    let admin = admin_key();
    let mut a = RegistryState::default();
    write_cbor(format!("{dir}/reg-a.bin"), &a);
    apply_delta(
        &mut a,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&key(0xA11CE), "alice", 100)),
    )
    .unwrap();
    write_cbor(format!("{dir}/reg-b.bin"), &a);
    apply_delta(
        &mut a,
        &admin.verifying_key(),
        &RegistryDelta::Claim(claim(&key(0xB0B5), "bob", 200)),
    )
    .unwrap();
    write_cbor(format!("{dir}/reg-c.bin"), &a);

    let params = freechan_name_registry::NameRegistryParams {
        admin_pubkey: admin.verifying_key().to_bytes(),
        genesis_issuer_cert: dummy_cert(),
        board_tag: "test".into(),
    };
    write_cbor(format!("{dir}/reg.params"), &params);
}
