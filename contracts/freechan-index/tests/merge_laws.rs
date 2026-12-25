//! Merge-law and admission tests for the index contract — both modes.
//! Drives the pure `state` algebra.

use ed25519_dalek::{Signer, SigningKey};
use freechan_common::v2::{NoticeAction, PostNotice, RegisterThread};
use freechan_index::defs::{
    apply_wrap, merge_peer, DeltaWrap, IndexParams, IndexState, ModeDelta, ModeState, TagState,
    REGISTRY_CAP, TAG_NOTICE_WINDOW, WINDOW_SIZE,
};

fn key(seed: u64) -> SigningKey {
    let mut b = [0u8; 32];
    b[..8].copy_from_slice(&seed.to_le_bytes());
    SigningKey::from_bytes(&b)
}

fn params(tag: Option<&str>) -> IndexParams {
    IndexParams {
        admin_pubkey: key(0xAD01).verifying_key().to_bytes(),
        genesis_issuer_cert: test_cert(),
        board_tag: "test".into(),
        tag: tag.map(|s| s.to_string()),
    }
}

fn test_cert() -> freechan_common::IssuerCert {
    // IssuerCert is verified in the thread-shards, not here; a dummy
    // stands in for these unit tests.
    freechan_common::IssuerCert {
        body: String::new(),
        signature_b64: String::new(),
    }
}

/// A signed OP whose tag block is `tags`; its thread_id is derived from
/// the body (the same identity rule the shard enforces).
fn op_for(
    author: &SigningKey,
    title: &str,
    tags: &[String],
    ts: i64,
) -> (freechan_common::v2::PostV2, [u8; 32]) {
    use freechan_common::v2::{PostV2, SigningBodyV2};
    let body = SigningBodyV2 {
        author: author.verifying_key().to_bytes(),
        author_name: None,
        timestamp: ts,
        content: "OP content".into(),
        title: Some(title.into()),
        tags: tags.to_vec(),
        media: None,
        post_refs: vec![],
    };
    let tid = freechan_common::v2::thread_id_from_op(&body);
    let sig = author.sign(&body.signing_bytes());
    let mut op = PostV2 {
        body,
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
        // The index does NOT re-verify the admission chain (that is the
        // shard's per-post job) — a placeholder credential is fine here.
        credential: freechan_common::SkeletonKeyCredential {
            body: String::new(),
            signature_b64: String::new(),
        },
        author_name: None, // mirrored body field (shard checks equality)
    };
    op.signature = sig;
    (op, tid)
}

fn register(
    author: &SigningKey,
    thread_id: [u8; 32],
    title: &str,
    tags: &[&str],
    ts: i64,
) -> RegisterThread {
    let mut rt = RegisterThread {
        thread_id,
        title: title.into(),
        tags: tags.iter().map(|s| s.to_string()).collect(),
        excerpt: "an excerpt".into(),
        thumb: None,
        thumb_hash: None,
        author: author.verifying_key().to_bytes(),
        ts,
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    rt.signature = author.sign(&rt.signing_bytes());
    rt
}

fn notice(signer: &SigningKey, thread_id: [u8; 32], post_id: [u8; 32], ts: i64) -> PostNotice {
    let mut n = PostNotice {
        thread_id,
        reply_post_id: post_id,
        author: signer.verifying_key().to_bytes(),
        ts,
        action: NoticeAction::Reply,
        preview: format!("reply at {ts}"),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    n.signature = signer.sign(&n.signing_bytes());
    n
}

fn wrapped(delta: ModeDelta, tags: Option<Vec<String>>) -> DeltaWrap {
    // Synthesize the signed OP the registration's tag block implies so
    // every register test exercises the op_post verification path.
    let op_post = match (&delta, &tags) {
        (ModeDelta::Register(rt), Some(body_tags)) => {
            // sign with whichever test key owns the registration
            let signer = if rt.author == alice_key().verifying_key().to_bytes() {
                alice_key()
            } else {
                bob_key()
            };
            let (op, _tid) = op_for(&signer, &rt.title, body_tags, rt.ts);
            Some(op)
        }
        _ => None,
    };
    DeltaWrap { delta, op_post }
}

fn index_state(tags: &[&str]) -> ModeState {
    let mut st = IndexState::default();
    st.tags = tags.iter().map(|s| s.to_string()).collect();
    ModeState::Index(st)
}

fn as_index(st: &mut ModeState) -> &mut IndexState {
    match st {
        ModeState::Index(i) => i,
        _ => panic!("expected index state"),
    }
}

fn index_to_tag() -> ModeState {
    ModeState::Tag(TagState::default())
}

fn alice_key() -> SigningKey {
    key(0xA11CE)
}
fn bob_key() -> SigningKey {
    key(0xB0B5)
}

const TID1: [u8; 32] = [1; 32];
const TID2: [u8; 32] = [2; 32];

// ─── Index mode: registration ────────────────────────────────────────

#[test]
fn register_admits_with_valid_tags() {
    let mut st = index_state(&["economics", "general"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    let rt = register(&alice, TID1, "Hello board", &["economics"], 100);
    apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Register(rt), Some(vec!["economics".into()])),
    )
    .expect("admitted");
    let idx = as_index(&mut st);
    assert_eq!(idx.registry.len(), 1);
    assert!(idx.threads.contains_key(&TID1));
}

#[test]
fn register_rejects_unknown_tag() {
    let mut st = index_state(&["economics"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    let rt = register(&alice, TID1, "Hello", &["not-a-thing"], 100);
    let err = apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Register(rt), Some(vec!["not-a-thing".into()])),
    )
    .unwrap_err();
    assert!(err.to_string().contains("not in the curated registry"));
    assert_eq!(as_index(&mut st).registry.len(), 0);
}

#[test]
fn register_rejects_tag_copy_mismatch() {
    // The OP body's tags (client-carried related-read result) differ
    // from the registration's tags ⇒ reject (tag-copy integrity).
    let mut st = index_state(&["economics", "gardening"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    let rt = register(&alice, TID1, "Hello", &["economics"], 100);
    let err = apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Register(rt), Some(vec!["gardening".into()])),
    )
    .unwrap_err();
    assert!(err.to_string().contains("tag block"));
    // missing read ⇒ reject-and-forget
    let rt2 = register(&alice, TID1, "Hello", &["economics"], 100);
    assert!(apply_wrap(&mut st, &p, &admin, wrapped(ModeDelta::Register(rt2), None)).is_err());
}

#[test]
fn register_is_idempotent_and_cap_rejects() {
    let mut st = index_state(&["general"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    let rt = register(&alice, TID1, "Hello", &["general"], 100);
    for _ in 0..2 {
        apply_wrap(
            &mut st,
            &p,
            &admin,
            wrapped(
                ModeDelta::Register(rt.clone()),
                Some(vec!["general".into()]),
            ),
        )
        .expect("idempotent");
    }
    assert_eq!(as_index(&mut st).registry.len(), 1);

    // fill to the hard cap: next registration rejected, nothing evicted
    as_index(&mut st).registry.clear();
    as_index(&mut st).threads.clear();
    let mut i: u32 = 0;
    while (as_index(&mut st).registry.len() as u64) < REGISTRY_CAP as u64 {
        let tid = {
            let mut t = [0u8; 32];
            t[..4].copy_from_slice(&i.to_be_bytes());
            t
        };
        let rt = register(&alice, tid, &format!("t{i}"), &["general"], 1000 + i as i64);
        apply_wrap(
            &mut st,
            &p,
            &admin,
            wrapped(ModeDelta::Register(rt), Some(vec!["general".into()])),
        )
        .unwrap_or_else(|e| panic!("fill failed at {i}: {e}"));
        i += 1;
    }
    let before = as_index(&mut st).registry.len();
    let rt = register(&alice, [9; 32], "overflow", &["general"], 99_999);
    let err = apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Register(rt), Some(vec!["general".into()])),
    )
    .unwrap_err();
    assert!(err.to_string().contains("hard cap"));
    assert_eq!(as_index(&mut st).registry.len(), before); // nothing evicted
}

// ─── Index mode: notices ─────────────────────────────────────────────

#[test]
fn notices_count_and_order_and_dedup() {
    let mut st = index_state(&["general"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t", &["general"], 10)),
            Some(vec!["general".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 20)), None),
    )
    .unwrap();
    // late-arriving OLDER notice: last_activity stays max, count grows
    apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [4; 32], 15)), None),
    )
    .unwrap();
    let idx = as_index(&mut st);
    let e = &idx.threads[&TID1];
    assert_eq!(e.reply_count, 2);
    assert_eq!(e.last_activity, 20);
    // dedup by reply_post_id
    apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 20)), None),
    )
    .unwrap();
    assert_eq!(as_index(&mut st).notices[&TID1].len(), 2);
}

#[test]
fn notice_for_unregistered_thread_rejected() {
    let mut st = index_state(&["general"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let bob = key(0xB0B5);
    assert!(apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 20)), None),
    )
    .is_err());
}

#[test]
fn window_evicts_least_recent_and_is_deterministic() {
    let mut st = index_state(&["general"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    // register WINDOW_SIZE+ threads; the oldest must fall out, registry intact
    for i in 0..(WINDOW_SIZE + 5) {
        let tid = {
            let mut t = [0u8; 32];
            t[..4].copy_from_slice(&(i as u32).to_be_bytes());
            t
        };
        apply_wrap(
            &mut st,
            &p,
            &admin,
            wrapped(
                ModeDelta::Register(register(&alice, tid, "t", &["general"], i as i64)),
                Some(vec!["general".into()]),
            ),
        )
        .expect("registered");
    }
    let idx = as_index(&mut st);
    assert_eq!(idx.registry.len(), WINDOW_SIZE + 5); // registry untouched
    assert_eq!(idx.threads.len(), WINDOW_SIZE); // window capped
                                                // the 5 oldest threads must be the evicted ones (deterministic)
    for i in 0..5 {
        let tid = {
            let mut t = [0u8; 32];
            t[..4].copy_from_slice(&(i as u32).to_be_bytes());
            t
        };
        assert!(
            !idx.threads.contains_key(&tid),
            "thread {i} should be evicted"
        );
    }
}

// ─── Admin tags ──────────────────────────────────────────────────────

#[test]
fn admin_tags_signed_and_versioned() {
    let mut st = index_state(&[]);
    let p = params(None);
    let admin = key(0xAD01);
    let admin_vk = admin.verifying_key();
    let mut tag = freechan_index::defs::AddTag {
        tag: "economics".into(),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    tag.signature = admin.sign(&freechan_index::tag_body("economics", true));
    apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::AddTag(tag), None),
    )
    .unwrap();
    assert_eq!(as_index(&mut st).tags, vec!["economics".to_string()]);
    assert_eq!(as_index(&mut st).tags_version, 1);
    // duplicate add: idempotent, no version bump
    let mut tag2 = freechan_index::defs::AddTag {
        tag: "economics".into(),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    tag2.signature = admin.sign(&freechan_index::tag_body("economics", true));
    apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::AddTag(tag2), None),
    )
    .unwrap();
    assert_eq!(as_index(&mut st).tags_version, 1);
    // non-admin rejected
    let mut tag3 = freechan_index::defs::AddTag {
        tag: "rogue".into(),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    let rogue = key(0x999);
    tag3.signature = rogue.sign(&freechan_index::tag_body("rogue", true));
    assert!(apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::AddTag(tag3), None)
    )
    .is_err());
}

// ─── Peer merge ──────────────────────────────────────────────────────

#[test]
fn peer_merge_union_is_order_free_and_cap_reasserting() {
    let mut a = index_state(&["general"]);
    let mut b = index_state(&["general"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    // a has TID1; b has TID1 + TID2 (same content for TID1)
    apply_wrap(
        &mut a,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t1", &["general"], 10)),
            Some(vec!["general".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut b,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t1", &["general"], 10)),
            Some(vec!["general".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut b,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&bob, TID2, "t2", &["general"], 20)),
            Some(vec!["general".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut b,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID2, [7; 32], 30)), None),
    )
    .unwrap();

    // merge a<-b and b<-a; both must converge
    let a_snapshot = decode_snapshot(&a);
    let b_snapshot = decode_snapshot(&b);
    let mut a1 = a.clone();
    merge_peer(&mut a1, b_snapshot.clone()).unwrap();
    let mut b1 = b.clone();
    merge_peer(&mut b1, a_snapshot).unwrap();
    assert_eq!(a1, b1, "convergence from either direction");
    match &a1 {
        ModeState::Index(i) => {
            assert_eq!(i.registry.len(), 2);
            assert_eq!(i.threads.len(), 2);
            assert_eq!(i.notices[&TID2].len(), 1);
        }
        _ => panic!(),
    }
}

fn decode_snapshot(st: &ModeState) -> ModeState {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(st, &mut buf).unwrap();
    ciborium::de::from_reader(&buf[..]).unwrap()
}

// ─── Tag mode ────────────────────────────────────────────────────────

#[test]
fn tag_register_membership_gate() {
    let p = params(Some("economics"));
    let admin = key(0xAD01).verifying_key();
    let mut st = ModeState::Tag(TagState::default());
    let alice = key(0xA11CE);
    // OP registered with economics ⇒ admits here
    apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t", &["economics"], 10)),
            Some(vec!["economics".into()]),
        ),
    )
    .expect("admitted");
    // another thread NOT carrying economics ⇒ rejected
    assert!(apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID2, "t2", &["gardening"], 20)),
            Some(vec!["gardening".into()]),
        ),
    )
    .is_err());
    match &st {
        ModeState::Tag(t) => {
            assert_eq!(t.threads.len(), 1);
            assert!(t.threads.contains_key(&TID1));
        }
        _ => panic!(),
    }
}

#[test]
fn tag_notice_window_truncates_and_requires_registration() {
    let p = params(Some("economics"));
    let admin = key(0xAD01).verifying_key();
    let mut st = ModeState::Tag(TagState::default());
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t", &["economics"], 10)),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    // notice BEFORE registration → reject-and-forget
    assert!(apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID2, [5; 32], 5)), None),
    )
    .is_err());
    // window: TAG_NOTICE_WINDOW+1 notices → oldest falls out
    for i in 0..(TAG_NOTICE_WINDOW + 1) {
        let pid = {
            let mut t = [0u8; 32];
            t[..4].copy_from_slice(&(i as u32).to_be_bytes());
            t
        };
        apply_wrap(
            &mut st,
            &p,
            &admin,
            wrapped(
                ModeDelta::Notice(notice(&bob, TID1, pid, 100 + i as i64)),
                None,
            ),
        )
        .unwrap();
    }
    match &st {
        ModeState::Tag(t) => {
            assert_eq!(t.notices[&TID1].len(), TAG_NOTICE_WINDOW);
            // newest retained; oldest (ts=100) evicted
            assert!(t.notices[&TID1].iter().all(|n| n.ts > 100));
        }
        _ => panic!(),
    }
}

#[test]
fn tag_peer_merge_converges() {
    let p = params(Some("economics"));
    let admin = key(0xAD01).verifying_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    let mut a = ModeState::Tag(TagState::default());
    let mut b = ModeState::Tag(TagState::default());
    let rt = register(&alice, TID1, "t", &["economics"], 10);
    let rt_b = register(&alice, TID2, "t2", &["economics"], 20);
    apply_wrap(
        &mut a,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(rt.clone()),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut b,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(rt.clone()),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut b,
        &p,
        &admin,
        wrapped(ModeDelta::Register(rt_b), Some(vec!["economics".into()])),
    )
    .unwrap();
    apply_wrap(
        &mut b,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID2, [7; 32], 30)), None),
    )
    .unwrap();
    let mut a1 = a.clone();
    merge_peer(&mut a1, decode_snapshot(&b)).unwrap();
    let mut b1 = b.clone();
    merge_peer(&mut b1, decode_snapshot(&a)).unwrap();
    assert_eq!(a1, b1);
}

// ─── Admin tombstone markers ──────

use freechan_common::v2::TombstoneNotice;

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

#[test]
fn tombstone_marker_admits_idempotent_and_never_decrements() {
    let mut st = index_state(&["general"]);
    let p = params(None);
    let admin = key(0xAD01);
    let admin_vk = admin.verifying_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t", &["general"], 10)),
            Some(vec!["general".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 20)), None),
    )
    .unwrap();
    assert_eq!(as_index(&mut st).threads[&TID1].reply_count, 1);

    // the marker lands and replays are no-ops
    let t = tombstone(&admin, [3; 32], TID1, "rule violation");
    for _ in 0..2 {
        apply_wrap(
            &mut st,
            &p,
            &admin_vk,
            wrapped(ModeDelta::TombstoneNotice(t.clone()), None),
        )
        .expect("tombstone admitted");
    }
    let idx = as_index(&mut st);
    assert_eq!(idx.tombstoned.len(), 1);
    assert_eq!(
        idx.threads[&TID1].reply_count, 1,
        "no in-contract counter decrement — counts derive at render"
    );
    assert_eq!(idx.notices[&TID1].len(), 1, "notices are never deleted");

    // a rogue signature is rejected outright, state untouched
    let rogue = tombstone(&key(0x999), [4; 32], TID1, "not the admin");
    let err = apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::TombstoneNotice(rogue), None),
    )
    .unwrap_err();
    assert!(err
        .to_string()
        .contains("invalid tombstone-notice signature"));
    assert_eq!(as_index(&mut st).tombstoned.len(), 1);
}

#[test]
fn tombstone_merge_laws_index_both_modes() {
    let p = params(None);
    let admin = key(0xAD01);
    let admin_vk = admin.verifying_key();
    let alice = key(0xA11CE);
    let bob = key(0xB0B5);
    let build = || -> ModeState {
        let mut st = index_state(&["general"]);
        apply_wrap(
            &mut st,
            &p,
            &admin_vk,
            wrapped(
                ModeDelta::Register(register(&alice, TID1, "t", &["general"], 10)),
                Some(vec!["general".into()]),
            ),
        )
        .unwrap();
        apply_wrap(
            &mut st,
            &p,
            &admin_vk,
            wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 20)), None),
        )
        .unwrap();
        st
    };
    let t = tombstone(&admin, [3; 32], TID1, "rule violation");
    let t_delta = |st: &mut ModeState| {
        apply_wrap(
            st,
            &p,
            &admin_vk,
            wrapped(ModeDelta::TombstoneNotice(t.clone()), None),
        )
        .unwrap();
    };

    // path A: tombstone-then-merge; path B: merge-then-tombstone
    let mut a = build();
    t_delta(&mut a);
    let mut b = build();
    let mut b_pre = b.clone();
    t_delta(&mut b_pre);
    merge_peer(&mut b, decode_snapshot(&b_pre)).unwrap();
    assert_eq!(a, b, "tombstone-then-merge == merge-then-tombstone");

    // both directions converge and the marker survives every order
    let mut plain = build();
    let mut plain_peer = plain.clone();
    t_delta(&mut plain_peer);
    merge_peer(&mut plain, decode_snapshot(&plain_peer)).unwrap();
    let mut back = plain_peer.clone();
    merge_peer(&mut back, decode_snapshot(&plain)).unwrap();
    assert_eq!(plain, back, "both directions byte-equal");
    match &plain {
        ModeState::Index(i) => assert_eq!(i.tombstoned.len(), 1),
        _ => panic!(),
    }

    // tag mode: same admission, same convergence
    let tp = params(Some("general"));
    let mut tag = ModeState::Tag(TagState::default());
    apply_wrap(
        &mut tag,
        &tp,
        &admin_vk,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t", &["general"], 10)),
            Some(vec!["general".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut tag,
        &tp,
        &admin_vk,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 20)), None),
    )
    .unwrap();
    apply_wrap(
        &mut tag,
        &tp,
        &admin_vk,
        wrapped(ModeDelta::TombstoneNotice(t.clone()), None),
    )
    .unwrap();
    match &tag {
        ModeState::Tag(tg) => {
            assert_eq!(tg.tombstoned.len(), 1);
            assert_eq!(tg.notices[&TID1].len(), 1, "tag window never deletes");
        }
        _ => panic!(),
    }
}

#[test]
fn tombstone_summary_moves_and_stays_deterministic() {
    let admin = key(0xAD01);
    let alice = key(0xA11CE);
    let build = || -> IndexState {
        let mut st = index_state(&["general"]);
        if let ModeState::Index(i) = &mut st {
            freechan_index::state::index_register(
                i,
                &register(&alice, TID1, "t", &["general"], 10),
            )
            .unwrap();
        }
        match st {
            ModeState::Index(i) => i,
            _ => unreachable!(),
        }
    };
    let without = freechan_index::state::index_summary(&build());
    let mut with_st = build();
    let t = tombstone(&admin, [3; 32], TID1, "rule violation");
    TombstoneNotice::union_into(&mut with_st.tombstoned, &t);
    let with = freechan_index::state::index_summary(&with_st);
    assert_ne!(
        without, with,
        "a peer missing the marker sees a summary delta"
    );
    assert_eq!(without.len(), 152, "empty marker set keeps the fixed size");
    assert_eq!(with.len(), 152 + 32);
    // the key bytes are appended verbatim, canonical order
    assert_eq!(&with[152..], &[3u8; 32]);
    // tag-mode summary moves the same way
    let mut tag = TagState::default();
    let s0 = freechan_index::state::tag_summary(&tag);
    TombstoneNotice::union_into(&mut tag.tombstoned, &t);
    let s1 = freechan_index::state::tag_summary(&tag);
    assert_ne!(s0, s1);
    assert_eq!(&s1[128..], &[3u8; 32]);
}

// ─── verify-merge corpus dump ────────────────────────────────────────

fn write_cbor(path: String, v: &impl serde::Serialize) {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(v, &mut buf).unwrap();
    std::fs::write(path, buf).unwrap();
}

#[test]
fn dump_verify_merge_corpus() {
    let dir = "/tmp/wp3-corpus";
    std::fs::create_dir_all(dir).unwrap();
    let admin_sk = key(0xAD01);
    let admin = admin_sk.verifying_key();
    let p = params(None);
    let mut idx = index_state(&["economics"]);

    apply_wrap(
        &mut idx,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(
                &alice_key(),
                TID1,
                "First thread",
                &["economics"],
                100,
            )),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    write_cbor(format!("{dir}/idx-a.bin"), &idx);

    apply_wrap(
        &mut idx,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(
                &alice_key(),
                TID2,
                "Second thread",
                &["economics"],
                200,
            )),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut idx,
        &p,
        &admin,
        wrapped(
            ModeDelta::Notice(notice(&bob_key(), TID1, [3; 32], 250)),
            None,
        ),
    )
    .unwrap();
    write_cbor(format!("{dir}/idx-b.bin"), &idx);

    apply_wrap(
        &mut idx,
        &p,
        &admin,
        wrapped(
            ModeDelta::Notice(notice(&bob_key(), TID2, [7; 32], 300)),
            None,
        ),
    )
    .unwrap();
    write_cbor(format!("{dir}/idx-c.bin"), &idx);

    // Ban-bearing state: the bump is add-only,
    // so the corpus carries a nonzero ban_epoch + populated ban set
    // through the merge/summary/delta checks.
    let mut bump = freechan_index::defs::BumpBanEpoch {
        epoch: 1,
        ban_digest: [9; 32],
        add_bans: vec![alice_key().verifying_key().to_bytes()],
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    bump.signature = admin_sk.sign(&bump.signing_bytes());
    apply_wrap(
        &mut idx,
        &p,
        &admin,
        wrapped(ModeDelta::BumpBanEpoch(bump), None),
    )
    .unwrap();
    write_cbor(format!("{dir}/idx-d.bin"), &idx);

    // tag-mode corpus
    let mut tag = index_to_tag();
    apply_wrap(
        &mut tag,
        &params(Some("economics")),
        &admin,
        wrapped(
            ModeDelta::Register(register(
                &alice_key(),
                TID1,
                "First thread",
                &["economics"],
                100,
            )),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    write_cbor(format!("{dir}/tag-a.bin"), &tag);
    apply_wrap(
        &mut tag,
        &params(Some("economics")),
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice_key(), TID2, "Second", &["economics"], 200)),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut tag,
        &params(Some("economics")),
        &admin,
        wrapped(
            ModeDelta::Notice(notice(&bob_key(), TID2, [7; 32], 300)),
            None,
        ),
    )
    .unwrap();
    write_cbor(format!("{dir}/tag-b.bin"), &tag);
    // Tombstone-bearing states: the marker rides c→d-style
    // transitions in BOTH modes so verify-merge replays the new delta
    // type through the real WASM boundary.
    apply_wrap(
        &mut idx,
        &p,
        &admin,
        wrapped(
            ModeDelta::TombstoneNotice(tombstone(&admin_sk, [3; 32], TID1, "rule violation")),
            None,
        ),
    )
    .unwrap();
    write_cbor(format!("{dir}/idx-e.bin"), &idx);
    apply_wrap(
        &mut tag,
        &params(Some("economics")),
        &admin,
        wrapped(
            ModeDelta::TombstoneNotice(tombstone(&admin_sk, [7; 32], TID2, "rule violation")),
            None,
        ),
    )
    .unwrap();
    write_cbor(format!("{dir}/tag-c.bin"), &tag);
    write_cbor(format!("{dir}/idx.params"), &params(None));
    write_cbor(format!("{dir}/tag.params"), &params(Some("economics")));
}

// ─── Golden vector: summary determinism ─────────────────────────

#[test]
fn summary_is_order_independent_golden_vector() {
    // Identical logical state assembled in two different delta orders
    // MUST produce byte-identical summaries.
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = alice_key();
    let bob = bob_key();

    // order 1: TID1, TID2, notice(TID1), notice(TID2)
    let mut o1 = index_state(&["economics"]);
    apply_wrap(
        &mut o1,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t1", &["economics"], 100)),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut o1,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID2, "t2", &["economics"], 200)),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut o1,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 250)), None),
    )
    .unwrap();
    apply_wrap(
        &mut o1,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID2, [7; 32], 300)), None),
    )
    .unwrap();

    // order 2: TID2 first, then its notice, then TID1, then its notice
    let mut o2 = index_state(&["economics"]);
    apply_wrap(
        &mut o2,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID2, "t2", &["economics"], 200)),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut o2,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID2, [7; 32], 300)), None),
    )
    .unwrap();
    apply_wrap(
        &mut o2,
        &p,
        &admin,
        wrapped(
            ModeDelta::Register(register(&alice, TID1, "t1", &["economics"], 100)),
            Some(vec!["economics".into()]),
        ),
    )
    .unwrap();
    apply_wrap(
        &mut o2,
        &p,
        &admin,
        wrapped(ModeDelta::Notice(notice(&bob, TID1, [3; 32], 250)), None),
    )
    .unwrap();

    // ALSO: the states themselves must be byte-identical (merge determinism)
    assert_eq!(o1, o2, "state equality across delta orders");

    let s1 = freechan_index::state::index_summary(as_index(&mut o1));
    let s2 = freechan_index::state::index_summary(as_index(&mut o2));
    assert_eq!(s1, s2, "summary byte-identity across delta orders");
    // fixed size: 16 buckets x 8 + registry digest 8 + ban_epoch 8 + tags_version 8 = 152
    assert_eq!(s1.len(), 152);
    // golden bytes pinned (canonical: empty tags list, known ids)
    assert_eq!(s1[128..136], {
        let mut rd = [0u8; 8];
        for d in &[TID1, TID2] {
            for i in 0..8 {
                rd[i] ^= d[i];
            }
        }
        rd
    });
}

// ─── BumpBanEpoch admin delta ─────────────────────────────────────

#[test]
fn ban_epoch_bump_monotonic_and_verified() {
    let admin = key(0xAD01);
    let vk = admin.verifying_key();

    let bump = |epoch: u64| {
        let mut b = freechan_index::defs::BumpBanEpoch {
            epoch,
            ban_digest: [0xAA; 32],
            add_bans: vec![],
            signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
        };
        b.signature = admin.sign(&b.signing_bytes());
        b
    };

    // epoch 2 then epoch 1 (out of order): 1 must be a no-op
    let mut st = freechan_index::defs::IndexState::default();
    freechan_index::state::admin_bump_ban_epoch(&mut st, &vk, &bump(2)).unwrap();
    assert_eq!(st.ban_epoch, 2);
    freechan_index::state::admin_bump_ban_epoch(&mut st, &vk, &bump(1)).unwrap();
    assert_eq!(st.ban_epoch, 2, "lower epoch must not regress");

    // equal epoch: also no-op (idempotent replay)
    freechan_index::state::admin_bump_ban_epoch(&mut st, &vk, &bump(2)).unwrap();
    assert_eq!(st.ban_epoch, 2);

    // bad signature rejected (sign over a different digest)
    let mut bad = bump(5);
    bad.ban_digest = [0xBB; 32];
    assert!(freechan_index::state::admin_bump_ban_epoch(&mut st, &vk, &bad).is_err());
    assert_eq!(st.ban_epoch, 2, "failed bump must not touch state");
}

#[test]
fn ban_epoch_apply_idempotent() {
    let admin = key(0xAD01);
    let bump3 = {
        let mut b = freechan_index::defs::BumpBanEpoch {
            epoch: 3,
            ban_digest: [7; 32],
            add_bans: vec![],
            signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
        };
        b.signature = admin.sign(&b.signing_bytes());
        b
    };
    let mut a = freechan_index::defs::IndexState::default();
    let mut b = freechan_index::defs::IndexState::default();
    freechan_index::state::admin_bump_ban_epoch(&mut a, &admin.verifying_key(), &bump3).unwrap();
    freechan_index::state::admin_bump_ban_epoch(&mut b, &admin.verifying_key(), &bump3).unwrap();
    assert_eq!(a, b);
}

// ─── Board-wide ban gate ────────────────────────────────────────

#[test]
fn board_ban_blocks_registration_and_notices() {
    let mut st = index_state(&["economics"]);
    let p = params(None);
    let admin = key(0xAD01);
    let admin_vk = admin.verifying_key();
    let alice = alice_key();
    let bob = bob_key();

    // ban alice at epoch 5
    let mut b = freechan_index::defs::BumpBanEpoch {
        epoch: 5,
        ban_digest: [9; 32],
        add_bans: vec![alice.verifying_key().to_bytes()],
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    b.signature = admin.sign(&b.signing_bytes());
    apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::BumpBanEpoch(b), None),
    )
    .expect("ban bump");
    assert!(as_index(&mut st)
        .bans
        .contains(&alice.verifying_key().to_bytes()));

    // alice's new registration: rejected (board-banned)
    let rt2 = register(&alice, TID2, "phantom thread", &["economics"], 200);
    let err = apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::Register(rt2), Some(vec!["economics".into()])),
    )
    .unwrap_err();
    assert!(err.to_string().contains("board-banned"));

    // alice's notice on her pre-ban thread: rejected
    let n = notice(&alice, TID1, [9u8; 32], 250);
    let err = apply_wrap(&mut st, &p, &admin_vk, wrapped(ModeDelta::Notice(n), None)).unwrap_err();
    assert!(err.to_string().contains("board-banned"));

    // bob (unbanned) still registers fine
    let rt3 = register(&bob, TID2, "Second", &["economics"], 200);
    apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::Register(rt3), Some(vec!["economics".into()])),
    )
    .expect("unbanned author registers");

    // Irreversible: a later epoch bump
    // carries only additions — it lifts nothing.
    let mut u = freechan_index::defs::BumpBanEpoch {
        epoch: 6,
        ban_digest: [9; 32],
        add_bans: vec![],
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    u.signature = admin.sign(&u.signing_bytes());
    apply_wrap(
        &mut st,
        &p,
        &admin_vk,
        wrapped(ModeDelta::BumpBanEpoch(u), None),
    )
    .expect("epoch bump");
    assert!(as_index(&mut st)
        .bans
        .contains(&alice.verifying_key().to_bytes()));

    // ...and a full-state merge never lifts her either: a peer that
    // never saw the ban unions it IN, never out (union, never replace).
    let mut peer = ModeState::Index(freechan_index::defs::IndexState::default());
    merge_peer(&mut peer, st.clone()).unwrap();
    let peer_snapshot = peer.clone();
    merge_peer(&mut st, peer_snapshot).unwrap();
    assert!(as_index(&mut st)
        .bans
        .contains(&alice.verifying_key().to_bytes()));
    assert!(as_index(&mut peer)
        .bans
        .contains(&alice.verifying_key().to_bytes()));
}

// ─── every OP carries >=1 tag ──────────────

#[test]
fn register_rejects_empty_tags() {
    let mut st = index_state(&["economics"]);
    let p = params(None);
    let admin = key(0xAD01).verifying_key();
    let alice = alice_key();
    let rt = register(&alice, TID1, "untagged thread", &[], 100);
    let err = apply_wrap(
        &mut st,
        &p,
        &admin,
        wrapped(ModeDelta::Register(rt), Some(vec![])),
    )
    .unwrap_err();
    assert!(err.to_string().contains("at least one tag"));
    assert_eq!(as_index(&mut st).registry.len(), 0);
    assert_eq!(as_index(&mut st).threads.len(), 0);
}

#[test]
fn forged_threads_and_notes_are_refused() {
    let admin = key(0xAD01).verifying_key();
    let tags = Some(vec!["general".to_string()]);
    for (p, empty) in [
        (params(None), index_state(&["general"])),
        (params(Some("general")), index_to_tag()),
    ] {
        let send =
            |st: &mut ModeState, delta| apply_wrap(st, &p, &admin, wrapped(delta, tags.clone()));
        let honest = register(&alice_key(), TID1, "title", &["general"], 10);
        let mut forged = honest.clone();
        forged.excerpt = "changed after signing".into();
        let mut st = empty;
        assert!(send(&mut st, ModeDelta::Register(forged)).is_err());
        send(&mut st, ModeDelta::Register(honest)).unwrap();

        let honest = notice(&bob_key(), TID1, [7; 32], 30);
        let mut forged = honest.clone();
        forged.preview = "changed after signing".into();
        assert!(send(&mut st, ModeDelta::Notice(forged)).is_err());
        send(&mut st, ModeDelta::Notice(honest)).unwrap();
    }
}
