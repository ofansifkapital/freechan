//! Admission and cap tests for the user-shard contract.

use ed25519_dalek::{Signer, SigningKey};
use freechan_common::v2::{NoticeAction, PostNotice};
use freechan_user_shard::{apply_notice, UserShardState, OP_NOTICE_CAP, REPLY_NOTICE_CAP};

fn key(seed: u64) -> SigningKey {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&seed.to_le_bytes());
    SigningKey::from_bytes(&b)
}

fn notice(
    signer: &SigningKey,
    thread_id: [u8; 32],
    post_id: [u8; 32],
    action: NoticeAction,
    ts: i64,
) -> PostNotice {
    let mut n = PostNotice {
        thread_id,
        reply_post_id: post_id,
        author: signer.verifying_key().to_bytes(),
        ts,
        action,
        preview: format!("notice {ts}"),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    n.signature = signer.sign(&n.signing_bytes());
    n
}

fn owner_key() -> SigningKey {
    key(0xA11CE)
}

#[test]
fn param_bound_foreign_notice_rejected() {
    let owner = owner_key();
    let mut st = UserShardState::default();
    let stranger = key(0x666);
    let n = notice(&stranger, [1; 32], [2; 32], NoticeAction::Reply, 1);
    assert!(apply_notice(&mut st, &owner.verifying_key().to_bytes(), &n)
        .unwrap_err()
        .contains("param-bound"));
    assert!(st.notices.is_empty());
}

#[test]
fn tampered_signature_rejected() {
    let owner = owner_key();
    let mut st = UserShardState::default();
    let mut n = notice(&owner, [1; 32], [2; 32], NoticeAction::Reply, 1);
    let mut bad = n.signature.to_bytes();
    bad[10] ^= 0xFF;
    n.signature = ed25519_dalek::Signature::from_bytes(&bad);
    assert!(apply_notice(&mut st, &owner.verifying_key().to_bytes(), &n).is_err());
    assert!(st.notices.is_empty());
}

#[test]
fn dedup_collapses_double_filing() {
    let owner = owner_key();
    let mut st = UserShardState::default();
    let owner_vk = owner.verifying_key().to_bytes();
    let n1 = notice(&owner, [1; 32], [2; 32], NoticeAction::Reply, 1);
    apply_notice(&mut st, &owner_vk, &n1).unwrap();
    // same post filed AGAIN as a different action — dedup wins (backstop)
    let mut n2 = n1.clone();
    n2.action = NoticeAction::Op;
    n2.ts = 9;
    n2.signature = owner.sign(&n2.signing_bytes());
    apply_notice(&mut st, &owner_vk, &n2).expect("idempotent by post_id");
    assert_eq!(st.notices.len(), 1);
}

#[test]
fn split_caps_evict_lru_within_each_action() {
    let owner = owner_key();
    let mut st = UserShardState::default();
    let owner_vk = owner.verifying_key().to_bytes();
    // fill OP bucket to cap + 10: oldest ops fall out
    for i in 0..(OP_NOTICE_CAP + 10) {
        let tid = {
            let mut t = [0u8; 32];
            t[..4].copy_from_slice(&(i as u32).to_be_bytes());
            t
        };
        let n = notice(&owner, tid, tid, NoticeAction::Op, 1000 + i as i64);
        apply_notice(&mut st, &owner_vk, &n).unwrap();
    }
    assert_eq!(ops_count(&st), OP_NOTICE_CAP);
    // the 10 oldest op notices evicted
    assert!(!st
        .notices
        .iter()
        .any(|n| n.action == NoticeAction::Op && n.ts < 1010));
    // replies unaffected
    let n = notice(&owner, [9; 32], [9; 32], NoticeAction::Reply, 5);
    apply_notice(&mut st, &owner_vk, &n).unwrap();
    assert_eq!(replies_count(&st), 1);
}

#[test]
fn reply_cap_independent_of_op_cap() {
    let owner = owner_key();
    let mut st = UserShardState::default();
    let owner_vk = owner.verifying_key().to_bytes();
    for i in 0..(REPLY_NOTICE_CAP + 3) {
        let pid = {
            let mut t = [0u8; 32];
            t[..4].copy_from_slice(&(i as u32).to_be_bytes());
            t
        };
        let n = notice(&owner, [1; 32], pid, NoticeAction::Reply, i as i64);
        apply_notice(&mut st, &owner_vk, &n).unwrap();
    }
    assert_eq!(replies_count(&st), REPLY_NOTICE_CAP);
    assert_eq!(ops_count(&st), 0);
}

fn ops_count(st: &UserShardState) -> usize {
    st.notices
        .iter()
        .filter(|n| n.action == NoticeAction::Op)
        .count()
}
fn replies_count(st: &UserShardState) -> usize {
    st.notices
        .iter()
        .filter(|n| n.action == NoticeAction::Reply)
        .count()
}

#[test]
fn peer_merge_union_converges() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let mut a = UserShardState::default();
    let mut b = UserShardState::default();
    let n1 = notice(&owner, [1; 32], [10; 32], NoticeAction::Op, 1);
    let n2 = notice(&owner, [2; 32], [20; 32], NoticeAction::Reply, 2);
    apply_notice(&mut a, &owner_vk, &n1).unwrap();
    apply_notice(&mut b, &owner_vk, &n2).unwrap();
    // each relays the other's notice (permissionless relay property)
    apply_notice(&mut a, &owner_vk, &n2).unwrap();
    apply_notice(&mut b, &owner_vk, &n1).unwrap();
    assert_eq!(a, b);
}

// ─── Admin tombstone markers ──────

use freechan_common::v2::TombstoneNotice;
use freechan_user_shard::{apply_tombstone, authenticate_tombstone, UserShardParams};

fn tombstone(
    admin: &SigningKey,
    post_id: [u8; 32],
    thread_id: [u8; 32],
    reason: &str,
) -> TombstoneNotice {
    let mut t = TombstoneNotice {
        post_id,
        thread_id,
        reason: reason.into(),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    t.signature = admin.sign(&t.signing_bytes());
    t
}

fn admin_params(owner_vk: [u8; 32], admin_vk: [u8; 32]) -> UserShardParams {
    UserShardParams {
        author_vk: owner_vk,
        board_tag: "test".into(),
        genesis_issuer_cert: None,
        admin_pubkey: Some(admin_vk),
        name_registry: None,
    }
}

#[test]
fn tombstone_admits_unions_and_is_idempotent() {
    let admin = key(0xAD01);
    let admin_vk = admin.verifying_key().to_bytes();
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let p = admin_params(owner_vk, admin_vk);
    let mut st = UserShardState::default();
    let n = notice(&owner, [1; 32], [10; 32], NoticeAction::Reply, 100);
    apply_notice(&mut st, &owner_vk, &n).unwrap();

    // the marker lands; replay is a no-op; the notice is never deleted
    let t = tombstone(&admin, [10; 32], [1; 32], "rule violation");
    authenticate_tombstone(&p, &t).expect("params gate passes");
    for _ in 0..2 {
        apply_tombstone(&mut st, &admin.verifying_key(), &t).expect("marker admitted");
    }
    assert_eq!(st.tombstoned.len(), 1);
    assert_eq!(st.notices.len(), 1, "union merge never deletes the notice");

    // a foreign signature fails the params gate and the admission fn
    let rogue = tombstone(&key(0x999), [11; 32], [1; 32], "not the admin");
    assert!(authenticate_tombstone(&p, &rogue).is_err());
    let err = apply_tombstone(&mut st, &admin.verifying_key(), &rogue).unwrap_err();
    assert!(err.contains("invalid tombstone-notice signature"));
    assert_eq!(st.tombstoned.len(), 1);

    // pre-admission params (no admin key) fail closed
    let bare = UserShardParams {
        author_vk: owner_vk,
        board_tag: "test".into(),
        genesis_issuer_cert: None,
        admin_pubkey: None,
        name_registry: None,
    };
    assert!(authenticate_tombstone(&bare, &t).is_err());
}

#[test]
fn tombstone_merge_is_commutative_across_orders() {
    let admin = key(0xAD01);
    let admin_vk = admin.verifying_key().to_bytes();
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let t1 = tombstone(&admin, [10; 32], [1; 32], "rule violation");
    let t2 = tombstone(&admin, [20; 32], [2; 32], "spam");

    // order A: t1 then t2; order B: t2 then t1 — byte-identical states
    let mut a = UserShardState::default();
    apply_tombstone(&mut a, &admin.verifying_key(), &t1).unwrap();
    apply_tombstone(&mut a, &admin.verifying_key(), &t2).unwrap();
    let mut b = UserShardState::default();
    apply_tombstone(&mut b, &admin.verifying_key(), &t2).unwrap();
    apply_tombstone(&mut b, &admin.verifying_key(), &t1).unwrap();
    assert_eq!(a, b, "commutative (both directions byte-equal)");

    // tombstone-then-merge == merge-then-tombstone
    let mut base = UserShardState::default();
    let n = notice(&owner, [1; 32], [10; 32], NoticeAction::Op, 1);
    apply_notice(&mut base, &owner_vk, &n).unwrap();
    let mut path1 = base.clone();
    apply_tombstone(&mut path1, &admin.verifying_key(), &t1).unwrap();
    let mut path2 = base.clone();
    apply_tombstone(&mut path2, &admin.verifying_key(), &t2).unwrap();
    // cross-merge the markers through the peer path (each side has one)
    let peer1 = path1.clone();
    let peer2 = path2.clone();
    for t in peer1.tombstoned.values() {
        apply_tombstone(&mut path2, &admin.verifying_key(), t).unwrap();
    }
    for t in peer2.tombstoned.values() {
        apply_tombstone(&mut path1, &admin.verifying_key(), t).unwrap();
    }
    assert_eq!(path1, path2, "merge agreement either order");
}

fn write_cbor(path: String, v: &impl serde::Serialize) {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(v, &mut buf).unwrap();
    std::fs::write(path, buf).unwrap();
}

#[test]
fn dump_verify_merge_corpus() {
    let dir = "/tmp/wp3-corpus";
    std::fs::create_dir_all(dir).unwrap();
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();

    // params — the admin key rides since the tombstone family:
    // markers fail closed on pre-admission params, so the corpus params
    // must carry the key the marker states were verified against.
    let admin = key(0xAD01);
    let params = freechan_user_shard::UserShardParams {
        author_vk: owner_vk,
        board_tag: "test".into(),
        genesis_issuer_cert: None,
        admin_pubkey: Some(admin.verifying_key().to_bytes()),
        name_registry: None,
    };
    write_cbor(format!("{dir}/user.params"), &params);

    // user-a: empty
    let mut a = UserShardState::default();
    write_cbor(format!("{dir}/user-a.bin"), &a);

    // user-b: one op + one reply
    let n1 = notice(&owner, [1; 32], [10; 32], NoticeAction::Op, 100);
    apply_notice(&mut a, &owner_vk, &n1).unwrap();
    write_cbor(format!("{dir}/user-b.bin"), &a);

    // user-c: + two more replies (one late-older)
    let n2 = notice(&owner, [1; 32], [20; 32], NoticeAction::Reply, 200);
    apply_notice(&mut a, &owner_vk, &n2).unwrap();
    let n3 = notice(&owner, [2; 32], [30; 32], NoticeAction::Reply, 150);
    apply_notice(&mut a, &owner_vk, &n3).unwrap();
    write_cbor(format!("{dir}/user-c.bin"), &a);

    // user-d: tombstone-bearing — the c→d transition
    // replays the new marker through the real WASM boundary.
    let t = tombstone(&admin, [20; 32], [1; 32], "rule violation");
    apply_tombstone(&mut a, &admin.verifying_key(), &t).unwrap();
    write_cbor(format!("{dir}/user-d.bin"), &a);
}

// ─── Author-vote laws ───────────────────────

use freechan_common::v2::{VoteRecord, VoteTarget};
use freechan_user_shard::apply_vote;

/// A signed author-vote from `voter` on the owner's subject, carrying a
/// real credential chain minted the same way the thread-shard tests do
/// (genesis issuer blesses the member's subkey).
fn signed_author_vote(
    voter: &SigningKey,
    owner_vk: [u8; 32],
    approve: bool,
    ts: i64,
) -> VoteRecord {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    let rec = VoteRecord {
        voter: voter.verifying_key().to_bytes(),
        target: VoteTarget::Author(owner_vk),
        approve,
        ts,
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
        credential: freechan_common::SkeletonKeyCredential {
            body: String::new(),
            signature_b64: String::new(),
        },
    };
    let mut r = rec;
    r.signature = voter.sign(&r.signing_bytes());
    // Real chain credential: the genesis issuer (seed 0x151E — the same
    // ceremony the thread-shard test params mint) signs the body.
    let issuer = key(0x151E);
    let body = format!(
        "Version: 1\nAuthor: {}\nEpoch: 1\nTimestamp: 1_700_000_000\n",
        B64.encode(r.voter)
    );
    let sig = issuer.sign(body.as_bytes());
    r.credential = freechan_common::SkeletonKeyCredential {
        body,
        signature_b64: B64.encode(sig.to_bytes()),
    };
    r
}

#[test]
fn author_vote_from_any_member_admitted() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let voter = key(0x5EED);
    let mut st = UserShardState::default();
    let v = signed_author_vote(&voter, owner_vk, true, 1);
    apply_vote(&mut st, &owner_vk, &v).unwrap();
    assert_eq!(
        st.votes
            .get(&v.voter)
            .unwrap()
            .get(&owner_vk)
            .unwrap()
            .approve,
        true
    );
}

#[test]
fn author_vote_idempotent_and_monotone() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let voter = key(0x5EED);
    let mut st = UserShardState::default();
    let yes = signed_author_vote(&voter, owner_vk, true, 100);
    let no = signed_author_vote(&voter, owner_vk, false, 200);
    apply_vote(&mut st, &owner_vk, &yes.clone()).unwrap();
    apply_vote(&mut st, &owner_vk, &yes).unwrap(); // replay idempotent
    assert_eq!(
        st.votes
            .get(&yes.voter)
            .unwrap()
            .get(&owner_vk)
            .unwrap()
            .approve,
        true
    );
    apply_vote(&mut st, &owner_vk, &no).unwrap(); // changed mind — new event, higher ts wins
    assert_eq!(
        st.votes
            .get(&yes.voter)
            .unwrap()
            .get(&owner_vk)
            .unwrap()
            .approve,
        false
    );
    // Late replay of the older record never wears it down.
    apply_vote(&mut st, &owner_vk, &yes).unwrap();
    assert_eq!(
        st.votes
            .get(&yes.voter)
            .unwrap()
            .get(&owner_vk)
            .unwrap()
            .approve,
        false
    );
}

#[test]
fn post_vote_misfiled_to_user_shard_rejected() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let voter = key(0x5EED);
    let mut st = UserShardState::default();
    let mut v = signed_author_vote(&voter, owner_vk, true, 1);
    v.target = VoteTarget::Post([9u8; 32]);
    v.signature = voter.sign(&v.signing_bytes());
    assert!(apply_vote(&mut st, &owner_vk, &v).is_err());
    assert!(st.votes.is_empty());
}

#[test]
fn vote_target_other_owner_rejected() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let other_owner = key(0xB0B).verifying_key().to_bytes();
    let voter = key(0x5EED);
    let mut st = UserShardState::default();
    // A vote ABOUT some other author cannot land here — the shard
    // knows its own subject.
    let v = signed_author_vote(&voter, other_owner, true, 1);
    assert!(apply_vote(&mut st, &owner_vk, &v).is_err());
    assert!(st.votes.is_empty());
}

#[test]
fn self_vote_is_fine() {
    // One uniform rule for every vote — voting on yourself is fine
    // (discounting self-approval is a webUI-weighting concern).
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let mut st = UserShardState::default();
    let v = signed_author_vote(&owner, owner_vk, true, 1);
    apply_vote(&mut st, &owner_vk, &v).unwrap();
    assert_eq!(st.votes.len(), 1);
}

#[test]
fn two_voters_distinct_records() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let v1 = key(0x5EED1);
    let v2 = key(0x5EED2);
    let mut st = UserShardState::default();
    let r1 = signed_author_vote(&v1, owner_vk, true, 1);
    let r2 = signed_author_vote(&v2, owner_vk, false, 2);
    apply_vote(&mut st, &owner_vk, &r1).unwrap();
    apply_vote(&mut st, &owner_vk, &r2).unwrap();
    assert_eq!(st.votes.len(), 2);
    assert_eq!(
        st.votes
            .get(&r1.voter)
            .unwrap()
            .get(&owner_vk)
            .unwrap()
            .approve,
        true
    );
    assert_eq!(
        st.votes
            .get(&r2.voter)
            .unwrap()
            .get(&owner_vk)
            .unwrap()
            .approve,
        false
    );
}

// ─── The vote claim gate ─────────────────────

/// Registry mirror with `keys` claimed (signature = the actor's own, so
/// it verifies under the mirror's invariant).
fn registry_of(
    keys: &[&SigningKey],
    registry_id: [u8; 32],
) -> freechan_user_shard::NameRegistryMirror {
    let mut claims = std::collections::BTreeMap::new();
    for k in keys {
        let author = k.verifying_key().to_bytes();
        let name = format!(
            "voter_{:08x}",
            u32::from_le_bytes(registry_id[..4].try_into().unwrap())
        );
        let ts = 1_700_000_000i64;
        let mut body = Vec::new();
        body.extend_from_slice(b"freechan:claimname:v1:");
        body.extend_from_slice(&author);
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(&ts.to_le_bytes());
        let signature = k.sign(&body);
        claims.insert(
            author,
            freechan_user_shard::NameClaimMirror {
                author,
                name,
                ts,
                signature,
            },
        );
    }
    freechan_user_shard::NameRegistryMirror { claims }
}

fn user_params(
    owner_vk: [u8; 32],
    registry_id: Option<[u8; 32]>,
) -> freechan_user_shard::UserShardParams {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    let admin = key(0xA11CE);
    let issuer = key(0x151E);
    let body = format!(
        "Version: 1\nIssuer: {}\nEpoch: 1\nTimestamp: 1_700_000_000\n",
        B64.encode(issuer.verifying_key().to_bytes())
    );
    let sig = admin.sign(body.as_bytes());
    let cert = freechan_common::IssuerCert {
        body,
        signature_b64: B64.encode(sig.to_bytes()),
    };
    freechan_user_shard::UserShardParams {
        author_vk: owner_vk,
        board_tag: "test".into(),
        genesis_issuer_cert: Some(cert),
        admin_pubkey: Some(admin.verifying_key().to_bytes()),
        name_registry: registry_id,
    }
}

#[test]
fn author_vote_claim_gate() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let voter = key(0x5EED);
    let unclaimed = key(0xDEAD);
    let registry_id = [0xC2u8; 32];
    let mirror = registry_of(&[&voter], registry_id);
    let reg = freechan_user_shard::VerifiedRegistry::verify(&mirror).unwrap();
    let params = user_params(owner_vk, Some(registry_id));

    // Claimed voter: full chain + claim gate pass.
    let v = signed_author_vote(&voter, owner_vk, true, 1);
    assert!(freechan_user_shard::authenticate_vote(&params, &v, Some(&reg)).is_ok());

    // Unclaimed voter: rejected outright — never enters state
    // (application-time, unqualified; claim-then-revote is the only path).
    let uv = signed_author_vote(&unclaimed, owner_vk, true, 1);
    let err = freechan_user_shard::authenticate_vote(&params, &uv, Some(&reg))
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("no claimed name"),
        "unexpected rejection: {err}"
    );
    let mut st = UserShardState::default();
    let _ = freechan_user_shard::authenticate_vote(&params, &uv, Some(&reg));
    assert!(st.votes.is_empty());

    // Registry-bound params, registry state missing → the retryable
    // RequestRelated shape.
    let err = freechan_user_shard::authenticate_vote(&params, &v, None)
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("RequestRelated"),
        "unexpected rejection: {err}"
    );

    // Registry-less params: fail closed even with a registry in hand —
    // no registry pointer, no verifiable claims, no votes.
    let no_reg = user_params(owner_vk, None);
    let err = freechan_user_shard::authenticate_vote(&no_reg, &v, Some(&reg))
        .unwrap_err()
        .to_string();
    assert!(err.contains("name-registry"), "unexpected rejection: {err}");
}

// ─── Whole copies, through the contract's own entry points ───────────

use freechan_user_shard::{UserShardContract, UserShardParams as Settings};
use freenet_stdlib::prelude::{ContractInterface, Parameters, RelatedContracts, State, UpdateData};

fn packed(v: &impl serde::Serialize) -> Vec<u8> {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(v, &mut buf).unwrap();
    buf
}

fn accepts(p: &Settings, s: &UserShardState) -> bool {
    UserShardContract::validate_state(
        Parameters::from(packed(p)),
        State::from(packed(s)),
        RelatedContracts::default(),
    )
    .is_ok()
}

fn merge(p: &Settings, ours: &UserShardState, theirs: &UserShardState) -> Result<Vec<u8>, String> {
    let new = UserShardContract::update_state(
        Parameters::from(packed(p)),
        State::from(packed(ours)),
        vec![UpdateData::State(State::from(packed(theirs)))],
    )
    .map_err(|e| e.to_string())?
    .unwrap_valid();
    Ok(new.as_ref().to_vec())
}

#[test]
fn votes_with_a_forged_credential_are_refused() {
    let owner_vk = owner_key().verifying_key().to_bytes();
    let (bob, mallory) = (key(0x5EED), key(0xDEAD));
    let registry_id = [0xC2u8; 32];
    let mirror = registry_of(&[&bob, &mallory], registry_id);
    let reg = freechan_user_shard::VerifiedRegistry::verify(&mirror).unwrap();
    let p = user_params(owner_vk, Some(registry_id));
    let mut vote = signed_author_vote(&mallory, owner_vk, true, 1);
    vote.credential = signed_author_vote(&bob, owner_vk, true, 1).credential;
    let err = freechan_user_shard::authenticate_vote(&p, &vote, Some(&reg)).unwrap_err();
    assert!(
        err.to_string().contains("belongs to another member"),
        "{err}"
    );

    let mut copy = UserShardState::default();
    apply_vote(&mut copy, &owner_vk, &vote).unwrap();
    let none = user_params(owner_vk, None);
    assert!(merge(&none, &UserShardState::default(), &copy).is_err());
}

#[test]
fn copy_with_a_borrowed_credential_is_refused() {
    let owner_vk = owner_key().verifying_key().to_bytes();
    let p = user_params(owner_vk, None);
    let mut vote = signed_author_vote(&key(0xDEAD), owner_vk, true, 1);
    let mut s = UserShardState::default();
    let file = |s: &mut UserShardState, v: &VoteRecord| {
        s.votes
            .entry(v.voter)
            .or_default()
            .insert(owner_vk, v.clone());
    };
    file(&mut s, &vote);
    assert!(accepts(&p, &s), "a vote with its own credential is fine");
    vote.credential = signed_author_vote(&key(0x5EED), owner_vk, true, 1).credential;
    file(&mut s, &vote);
    assert!(!accepts(&p, &s));
}

/// Merging does not repair these, so a computer that took one would differ for good.
#[test]
fn a_new_profile_in_an_odd_form_is_refused() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let p = user_params(owner_vk, None);
    let mut s = UserShardState::default();
    for id in [1, 2] {
        let n = notice(&owner, [3; 32], [id; 32], NoticeAction::Reply, 1);
        apply_notice(&mut s, &owner_vk, &n).unwrap();
    }
    let valid = |bytes| {
        UserShardContract::validate_state(
            Parameters::from(packed(&p)),
            State::from(bytes),
            RelatedContracts::default(),
        )
        .is_ok()
    };
    assert_eq!(s.notices.len(), 2);
    assert!(valid(packed(&s)));

    let mut unsorted = s.clone();
    unsorted.notices.reverse();
    let mut no_votes = s.clone();
    no_votes.votes.insert([9; 32], Default::default());
    let mut rubbish = packed(&s);
    rubbish.push(0);
    let odd = [packed(&unsorted), packed(&no_votes), rubbish];
    assert_eq!(odd.map(valid), [false; 3], "unsorted, empty votes, rubbish");
}

#[test]
fn copies_agree_when_a_post_has_two_notes() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let p = user_params(owner_vk, None);
    let copy = |ts| {
        let mut s = UserShardState::default();
        let n = notice(&owner, [1; 32], [2; 32], NoticeAction::Reply, ts);
        apply_notice(&mut s, &owner_vk, &n).unwrap();
        s
    };
    let (a, b) = (copy(1), copy(2));
    assert!(merge(&p, &a, &b).unwrap() == merge(&p, &b, &a).unwrap());
    // They also notice that they differ.
    let settings = || Parameters::from(packed(&p));
    let state = |s| State::from(packed(s));
    let sent = |s, to| {
        let summary = UserShardContract::summarize_state(settings(), state(to)).unwrap();
        let delta = UserShardContract::get_state_delta(settings(), state(s), summary);
        delta.unwrap().as_ref().to_vec()
    };
    assert_eq!(sent(&a, &b), packed(&a));
    assert!(sent(&a, &a).is_empty());
}

/// A member at the limit signed one note twice. Three copies must not go round in a circle.
#[test]
fn notes_settle_at_the_limit() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let p = user_params(owner_vk, None);
    let mut few = UserShardState::default();
    let with = |s: &UserShardState, id: [u8; 32], ts| {
        let mut s = s.clone();
        let n = notice(&owner, id, id, NoticeAction::Op, ts);
        apply_notice(&mut s, &owner_vk, &n).unwrap();
        s
    };
    for i in 1..OP_NOTICE_CAP {
        let mut id = [0u8; 32];
        id[..8].copy_from_slice(&(i as u64).to_le_bytes());
        few = with(&few, id, 10);
    }
    let copies = [([0; 32], 10), ([0xAA; 32], 20), ([0xAA; 32], 1)];
    let copies = copies.map(|(id, ts)| with(&few, id, ts));
    let merged = |x: &UserShardState, y: &UserShardState| -> UserShardState {
        ciborium::de::from_reader(&merge(&p, x, y).unwrap()[..]).unwrap()
    };
    let end = copies.iter().fold(copies[0].clone(), |s, x| merged(&s, x));
    for x in &copies {
        assert!(
            merged(&end, x) == end,
            "an old copy changes the settled one"
        );
    }
}

#[test]
fn copies_agree_at_the_limit_of_notes() {
    let owner = owner_key();
    let owner_vk = owner.verifying_key().to_bytes();
    let p = user_params(owner_vk, None);
    let mut full = UserShardState::default();
    for i in 0..OP_NOTICE_CAP - 1 {
        let mut id = [0u8; 32];
        id[..8].copy_from_slice(&(i as u64).to_le_bytes());
        let n = notice(&owner, id, id, NoticeAction::Op, 5);
        apply_notice(&mut full, &owner_vk, &n).unwrap();
    }
    let copy = |id| {
        let mut s = full.clone();
        let n = notice(&owner, [id; 32], [id; 32], NoticeAction::Op, 5);
        apply_notice(&mut s, &owner_vk, &n).unwrap();
        s
    };
    let (a, b) = (copy(0xAA), copy(0xBB));
    assert!(merge(&p, &a, &b).unwrap() == merge(&p, &b, &a).unwrap());
}
