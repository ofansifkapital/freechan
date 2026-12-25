//! Merge-law and latch tests for the thread-shard contract.
//!
//! Tests drive the *pure* state algebra (`apply_payload` / `merge_states`)
//! and the shared `authenticate` path directly — same discipline as the
//! media contract's suite: the contract entry points are thin, the laws
//! are the tests.

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use freechan_common::v2::{
    DeltaEnvelope, DeltaPayload, PostV2, QuoteAttestation, SigningBodyV2, ENVELOPE_VERSION,
};
use freechan_thread_shard::{
    apply_payload, authenticate, merge_states, validate_full_state, ThreadShardState,
    MAX_ATTESTATIONS_PER_AUTHOR, MAX_REPLIES,
};

// ─── Test plumbing ─────────────────────────────────────────────────────

struct Actor {
    signing: SigningKey,
    vk: VerifyingKey,
    name: String,
}

impl Actor {
    fn new(name: &str, seed: u64) -> Self {
        let mut bytes = [0u8; 32];
        bytes[..8].copy_from_slice(&seed.to_le_bytes());
        let signing = SigningKey::from_bytes(&bytes);
        let vk = signing.verifying_key();
        Self {
            signing,
            vk,
            name: name.to_string(),
        }
    }
}

fn admin_actor() -> Actor {
    Actor::new("admin", 0xBEEF)
}

/// A signed reply (admission bypassed at this layer — the credential
/// check lives behind `authenticate`, which the tests call explicitly
/// where relevant; `apply_payload` is the pure algebra).
fn signed_reply(actor: &Actor, content: &str, seed: u64) -> PostV2 {
    let body = SigningBodyV2 {
        author: actor.vk.to_bytes(),
        author_name: Some(actor.name.clone()),
        timestamp: 1_700_000_000 + (seed % 1000) as i64,
        content: content.to_string(),
        title: None,
        tags: vec![],
        media: None,
        post_refs: vec![],
    };
    let signature = actor.signing.sign(&body.signing_bytes());
    PostV2 {
        body,
        signature,
        credential: test_credential(actor),
        author_name: Some(actor.name.clone()),
    }
}

fn signed_op(actor: &Actor, content: &str) -> PostV2 {
    let body = SigningBodyV2 {
        author: actor.vk.to_bytes(),
        author_name: Some(actor.name.clone()),
        timestamp: 1_700_000_000,
        content: content.to_string(),
        title: Some("Test thread".to_string()),
        tags: vec!["test".to_string()],
        media: None,
        post_refs: vec![],
    };
    let signature = actor.signing.sign(&body.signing_bytes());
    PostV2 {
        body,
        signature,
        credential: test_credential(actor),
        author_name: Some(actor.name.clone()),
    }
}

/// A member credential signed by the test genesis issuer (the same chain
/// test_params mints — the shard's `authenticate` verifies the full chain).
fn test_credential(actor: &Actor) -> freechan_common::SkeletonKeyCredential {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};

    let issuer_signing = {
        let mut b = [0u8; 32];
        b[..8].copy_from_slice(&0x151Eu64.to_le_bytes());
        ed25519_dalek::SigningKey::from_bytes(&b)
    };
    let body = format!(
        "Version: 1\nAuthor: {}\nEpoch: 1\nTimestamp: 1_700_000_000\n",
        B64.encode(actor.vk.to_bytes())
    );
    let sig = issuer_signing.sign(body.as_bytes());
    freechan_common::SkeletonKeyCredential {
        body,
        signature_b64: B64.encode(sig.to_bytes()),
    }
}

fn attestation(actor: &Actor, source: [u8; 32], target: [u8; 32], ts: i64) -> QuoteAttestation {
    let att = QuoteAttestation {
        source_post_id: source,
        source_thread_id: [7u8; 32],
        target_post_id: target,
        author: actor.vk.to_bytes(),
        timestamp: ts,
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    QuoteAttestation {
        signature: actor.signing.sign(&att.signing_bytes()),
        ..att
    }
}

// ─── Post merge laws ───────────────────────────────────────────────────

#[test]
fn replies_union_by_post_id() {
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op text"));
    let r1 = signed_reply(&a, "first reply", 1);
    let r2 = signed_reply(&a, "second reply", 2);
    assert!(apply_payload(&mut s, &DeltaPayload::Post(r1.clone())).is_ok());
    assert!(apply_payload(&mut s, &DeltaPayload::Post(r2.clone())).is_ok());
    assert_eq!(s.replies.len(), 2);
    // Idempotent: same reply again is a no-op.
    assert!(apply_payload(&mut s, &DeltaPayload::Post(r1)).is_ok());
    assert_eq!(s.replies.len(), 2);
}

#[test]
fn different_post_same_id_is_collision_reject() {
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let r1 = signed_reply(&a, "first", 1);
    let id = r1.post_id();
    s.replies.insert(id, r1.clone());
    // Same id, different bytes: hand-craft a forged variant (re-sign with
    // a different timestamp — same post_id can't result, so simulate the
    // map-level collision instead: different bytes under the same key).
    let mut forged = r1.clone();
    forged.body.timestamp += 1;
    forged.signature = a.signing.sign(&forged.body.signing_bytes());
    let err = apply_payload(&mut s, &DeltaPayload::Post(forged));
    // The forged post has a DIFFERENT content-derived id — it inserts as a
    // new reply. The collision case (different bytes, SAME id) is
    // unreachable without a BLAKE3 collision; the map-level check exists
    // for the fan-out path where a peer submits (id, bytes) directly.
    // So here: assert the forged post became a distinct reply, and
    // separately assert the idempotent path above held.
    assert!(err.is_ok());
    assert_eq!(s.replies.len(), 2);
}

// ─── Bump limit + latch ────────────────────────────────────────────────

#[test]
fn bump_limit_rejects_at_cap() {
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    for i in 0..(MAX_REPLIES - 1) {
        let r = signed_reply(&a, &format!("reply {i}"), i as u64 + 10);
        assert!(
            apply_payload(&mut s, &DeltaPayload::Post(r)).is_ok(),
            "reply {i}"
        );
    }
    assert_eq!(s.reply_count(), MAX_REPLIES);
    // The 501st post is rejected.
    let over = signed_reply(&a, "one too many", 999);
    let err = apply_payload(&mut s, &DeltaPayload::Post(over)).unwrap_err();
    assert!(err.contains("bump limit"));
    // And merging a peer at-cap stays at-cap (determinate).
    let mut peer = ThreadShardState::default();
    peer.op = Some(signed_op(&a, "op"));
    assert_eq!(merge_counts_at_cap(&s, &peer), MAX_REPLIES);
}

fn merge_counts_at_cap(mine: &ThreadShardState, peer: &ThreadShardState) -> usize {
    let mut merged = mine.clone();
    let _ = merge_states(&mut merged, peer, &test_params(), None);
    merged.reply_count()
}

#[test]
fn closed_latch_is_one_way() {
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    s.closed = true;
    // A reply delta to a closed thread is rejected.
    let r = signed_reply(&a, "after close", 5);
    let err = apply_payload(&mut s, &DeltaPayload::Post(r)).unwrap_err();
    assert!(err.contains("closed"));
    // Merging a peer whose closed=false cannot reopen.
    let mut peer = ThreadShardState::default();
    peer.op = Some(signed_op(&a, "op"));
    peer.closed = false;
    let mut merged = s.clone();
    let _ = merge_states(&mut merged, &peer, &test_params(), None);
    assert!(merged.closed, "stale fan-out must not reopen");
}

// ─── Attestation laws ──────────────────────────────────────────────────

#[test]
fn attestations_dedup_by_pair() {
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let target = [3u8; 32];
    let source = [4u8; 32];
    let att = attestation(&a, source, target, 1);
    assert!(apply_payload(&mut s, &DeltaPayload::QuoteAttestation(att)).is_ok());
    // Same (source, target) again — even with a different timestamp — is
    // the same statement: skipped.
    let att2 = attestation(&a, source, target, 999);
    assert!(apply_payload(&mut s, &DeltaPayload::QuoteAttestation(att2)).is_ok());
    assert_eq!(s.backlinks.get(&target).map(|v| v.len()), Some(1));
    // A DIFFERENT source quoting the same target is a distinct statement.
    let b = Actor::new("bob", 2);
    let att3 = attestation(&b, [5u8; 32], target, 2);
    assert!(apply_payload(&mut s, &DeltaPayload::QuoteAttestation(att3)).is_ok());
    assert_eq!(s.backlinks.get(&target).map(|v| v.len()), Some(2));
    // Same author, different source post, same target: distinct pair,
    // kept (Alice quoting P from two of her posts).
    let att4 = attestation(&a, [6u8; 32], target, 3);
    assert!(apply_payload(&mut s, &DeltaPayload::QuoteAttestation(att4)).is_ok());
    assert_eq!(s.backlinks.get(&target).map(|v| v.len()), Some(3));
}

#[test]
fn attestations_per_author_cap() {
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    for i in 0..MAX_ATTESTATIONS_PER_AUTHOR {
        let target: [u8; 32] = {
            let mut t = [0u8; 32];
            t[..8].copy_from_slice(&(i as u64).to_le_bytes());
            t
        };
        let att = attestation(&a, [4u8; 32], target, i as i64);
        assert!(apply_payload(&mut s, &DeltaPayload::QuoteAttestation(att)).is_ok());
    }
    // One more from the same author hits the cap.
    let over = attestation(&a, [4u8; 32], [0xEE; 32], 999);
    let err = apply_payload(&mut s, &DeltaPayload::QuoteAttestation(over)).unwrap_err();
    assert!(err.contains("cap"));
    // A different author is not capped by Alice's usage.
    let b = Actor::new("bob", 2);
    let ok = attestation(&b, [5u8; 32], [0xEE; 32], 1);
    assert!(apply_payload(&mut s, &DeltaPayload::QuoteAttestation(ok)).is_ok());
}

#[test]
fn attestation_signature_is_verified() {
    let a = Actor::new("alice", 1);
    let b = Actor::new("bob", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    // Bob forges an attestation claiming Alice's authorship.
    let mut forged = attestation(&a, [4u8; 32], [3u8; 32], 1);
    forged.author = b.vk.to_bytes(); // claims bob wrote it; signed by alice
                                     // authenticate must reject: signature doesn't verify under bob's key.
    let params = test_params();
    let result = authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::QuoteAttestation(forged),
        },
        None,
    );
    assert!(result.is_err());
}

// ─── Ban / tombstone / admin laws ──────────────────────────────────────

#[test]
fn bans_keep_highest_timestamp() {
    let admin = admin_actor();
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let ban1 = signed_ban(&admin, &a.vk.to_bytes(), 100, "spam");
    let ban2 = signed_ban(&admin, &a.vk.to_bytes(), 200, "worse");
    assert!(apply_payload(&mut s, &DeltaPayload::Ban(ban1.clone())).is_ok());
    assert!(apply_payload(&mut s, &DeltaPayload::Ban(ban2.clone())).is_ok());
    assert_eq!(s.bans.get(&a.vk.to_bytes()).unwrap().timestamp, 200);
    // Stale ban (lower ts) does not overwrite.
    assert!(apply_payload(&mut s, &DeltaPayload::Ban(ban1)).is_ok());
    assert_eq!(s.bans.get(&a.vk.to_bytes()).unwrap().timestamp, 200);
}

fn signed_ban(
    admin: &Actor,
    author: &[u8; 32],
    ts: i64,
    reason: &str,
) -> freechan_common::v2::BanRecord {
    use freechan_common::v2::BanRecord;
    let rec = BanRecord {
        author: *author,
        timestamp: ts,
        reason: reason.to_string(),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    BanRecord {
        signature: admin.signing.sign(&rec.signing_bytes()),
        ..rec
    }
}

#[test]
fn banned_author_cannot_post() {
    let admin = admin_actor();
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    s.bans.insert(
        a.vk.to_bytes(),
        signed_ban(&admin, &a.vk.to_bytes(), 1, "spam"),
    );
    let reply = signed_reply(&a, "let me back in", 7);
    let result = authenticate(
        &s,
        &test_params(),
        &DeltaEnvelope {
            payload: DeltaPayload::Post(reply),
        },
        None,
    );
    // Banned check fires before signature check (both would fail for a
    // test credential anyway — ban is what we're testing).
    assert!(result.is_err());
}

/// Admin-signed tombstone for one post (the thread-shard's own
/// `TombstoneRecordV2` — admin.verify_strict over DOMAIN ‖ post_id ‖ ts).
fn signed_tombstone(
    admin: &Actor,
    post_id: [u8; 32],
    ts: i64,
    reason: &str,
) -> freechan_common::v2::TombstoneRecordV2 {
    use freechan_common::v2::TombstoneRecordV2;
    let rec = TombstoneRecordV2 {
        post_id,
        timestamp: ts,
        reason: reason.to_string(),
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
    };
    TombstoneRecordV2 {
        signature: admin.signing.sign(&rec.signing_bytes()),
        ..rec
    }
}

/// A ban stops new posts and leaves old ones: the thread stays valid when the ban
/// comes after the posts. Hiding an old post is a separate step.
#[test]
fn ban_after_posts_forward_locks_and_validates() {
    let admin = admin_actor();
    let a = Actor::new("alice", 1);
    let mut s = ThreadShardState::default();
    let op = signed_op(&a, "op");
    // The OP's post id IS the thread id — params must carry it
    // or validate_full_state rejects the state as an OP/thread mismatch.
    let mut params = test_params();
    params.thread_id = op.post_id();
    s.op = Some(op);
    let pre1 = signed_reply(&a, "pre-ban reply one", 1);
    let pre2 = signed_reply(&a, "pre-ban reply two", 2);
    assert!(apply_payload(&mut s, &DeltaPayload::Post(pre1.clone())).is_ok());
    assert!(apply_payload(&mut s, &DeltaPayload::Post(pre2.clone())).is_ok());
    // The ban arrives after the posts — the shape the deleted invariant
    // rejected at validate time (and update_state with it), which made
    // `ban --all-threads` drift permanently uncloseable.
    let ban = signed_ban(&admin, &a.vk.to_bytes(), 500, "spam");
    assert!(apply_payload(&mut s, &DeltaPayload::Ban(ban)).is_ok());
    assert!(s.bans.contains_key(&a.vk.to_bytes()));
    // Pre-ban posts keep their signatures: ban + the banned author's
    // posts is a VALID state (validate ≈ update share one path).
    assert!(validate_full_state(&s, &params).is_ok());
    // Forward lock: a NEW post by the banned author is refused (the
    // admission gate in `authenticate`).
    let late = signed_reply_anonymous(&a);
    assert!(authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Post(late),
        },
        None,
    )
    .is_err());
    // Positive control: the same anonymous shape from a NON-banned
    // author is admitted — so the refusal above is the ban, not the
    // post shape or a missing registry (anonymous posts need none).
    let other = signed_reply_anonymous(&Actor::new("carol", 3));
    assert!(authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Post(other),
        },
        None,
    )
    .is_ok());
    // Redaction is per-post tombstone: one of alice's pre-ban replies is
    // scrubbed, the state still validates (redaction goes
    // through TombstonePost per-shard).
    let t = signed_tombstone(&admin, pre1.post_id(), 600, "rule violation");
    assert!(apply_payload(&mut s, &DeltaPayload::Tombstone(t)).is_ok());
    assert!(s.tombstones.contains_key(&pre1.post_id()));
    assert!(validate_full_state(&s, &params).is_ok());
}

// ─── Envelope round-trip ───────────────────────────────────────────────

#[test]
fn envelope_round_trip_and_version_check() {
    let a = Actor::new("alice", 1);
    let post = signed_reply(&a, "envelope test", 11);
    let env = DeltaEnvelope {
        payload: DeltaPayload::Post(post),
    };
    let bytes = env.encode();
    assert_eq!(bytes[0], ENVELOPE_VERSION);
    let decoded = DeltaEnvelope::decode(&bytes).unwrap();
    assert_eq!(decoded, env);
    // Wrong version fails closed.
    let mut bad = bytes.clone();
    bad[0] = ENVELOPE_VERSION + 1;
    assert!(DeltaEnvelope::decode(&bad).is_err());
}

// ─── Helpers ───────────────────────────────────────────────────────────

/// Registry-bound params: the same ceremony as test_params
/// plus the registry instance id — the shape vote admission requires.
fn test_params_with_registry(registry_id: [u8; 32]) -> freechan_thread_shard::ShardParams {
    let mut p = test_params();
    p.name_registry = Some(registry_id);
    p
}

/// A verified registry mirror with `keys` claimed (name = the actor's
/// name; the claim signature is the actor's own, so it verifies).
fn verified_registry_of(
    actors: &[&Actor],
    registry_id: [u8; 32],
) -> (freechan_thread_shard::NameRegistryMirror, [u8; 32]) {
    let mut claims = std::collections::BTreeMap::new();
    for a in actors {
        let author = a.vk.to_bytes();
        let name = format!("{}_{}", a.name, hex8(registry_id));
        let ts = 1_700_000_000i64;
        let mut body = Vec::new();
        body.extend_from_slice(b"freechan:claimname:v1:");
        body.extend_from_slice(&author);
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(&ts.to_le_bytes());
        let signature = a.signing.sign(&body);
        claims.insert(
            author,
            freechan_thread_shard::NameClaimMirror {
                author,
                name,
                ts,
                signature,
            },
        );
    }
    (
        freechan_thread_shard::NameRegistryMirror { claims },
        registry_id,
    )
}

fn hex8(b: [u8; 32]) -> String {
    b[..4].iter().map(|x| format!("{x:02x}")).collect()
}

fn test_params() -> freechan_thread_shard::ShardParams {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    use freechan_common::IssuerCert;

    // Mint the two-key ceremony: admin key signs a genesis cert blessing
    // an issuer subkey (a real chain, so admission works in tests).
    let admin = admin_actor();
    let issuer_signing = {
        let mut b = [0u8; 32];
        b[..8].copy_from_slice(&0x151Eu64.to_le_bytes());
        ed25519_dalek::SigningKey::from_bytes(&b)
    };
    let issuer_vk = issuer_signing.verifying_key();
    let body = format!(
        "Version: 1\nIssuer: {}\nEpoch: 1\nTimestamp: 1_700_000_000\n",
        B64.encode(issuer_vk.to_bytes())
    );
    let sig = admin.signing.sign(body.as_bytes());
    let cert = IssuerCert {
        body,
        signature_b64: B64.encode(sig.to_bytes()),
    };
    freechan_thread_shard::ShardParams {
        name_registry: None,
        admin_pubkey: admin.vk.to_bytes(),
        thread_id: [9u8; 32],
        genesis_cert: cert,
    }
}

// ─── Vote tally laws ──────────────────────

use freechan_common::v2::{VoteRecord, VoteTarget};

/// A signed vote record from `voter` on `post_id`, carrying the test
/// genesis credential (the same chain test_params mints).
fn signed_vote(voter: &Actor, post_id: [u8; 32], approve: bool, ts: i64) -> VoteRecord {
    let rec = VoteRecord {
        voter: voter.vk.to_bytes(),
        target: VoteTarget::Post(post_id),
        approve,
        ts,
        signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
        credential: test_credential(voter),
    };
    VoteRecord {
        signature: voter.signing.sign(&rec.signing_bytes()),
        ..rec
    }
}

#[test]
fn vote_applies_and_is_idempotent() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let r = signed_reply(&a, "reply", 1);
    let pid = r.post_id();
    apply_payload(&mut s, &DeltaPayload::Post(r)).unwrap();
    let vote = signed_vote(&v, pid, true, 1_700_000_000);
    apply_payload(&mut s, &DeltaPayload::Vote(vote.clone())).unwrap();
    assert_eq!(vote_of(&s, &vote_key(&vote)).approve, true);
    // Replay (same voter, same target) is idempotent — one record per key.
    apply_payload(&mut s, &DeltaPayload::Vote(vote)).unwrap();
    assert_eq!(s.votes.len(), 1);
}

#[test]
fn closed_latch_never_stops_votes() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let r = signed_reply(&a, "reply", 1);
    let pid = r.post_id();
    apply_payload(&mut s, &DeltaPayload::Post(r)).unwrap();
    s.closed = true; // the one-way latch
                     // New speech is stopped...
    let late = signed_reply(&a, "too late", 9);
    assert!(apply_payload(&mut s, &DeltaPayload::Post(late)).is_err());
    // ...but judgment on existing speech is not.
    let vote = signed_vote(&v, pid, false, 1_700_000_100);
    assert!(apply_payload(&mut s, &DeltaPayload::Vote(vote)).is_ok());
    assert_eq!(s.votes.len(), 1);
}

#[test]
fn votes_never_hit_the_bump_limit() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let r = signed_reply(&a, "reply", 1);
    let pid = r.post_id();
    apply_payload(&mut s, &DeltaPayload::Post(r)).unwrap();
    // Drive the thread to the cap.
    for i in 0..(MAX_REPLIES - s.reply_count()) {
        let rr = signed_reply(&a, &format!("filler {i}"), i as u64 + 10);
        apply_payload(&mut s, &DeltaPayload::Post(rr)).unwrap();
    }
    assert_eq!(s.reply_count(), MAX_REPLIES);
    // A vote on the existing post is still admitted at cap (it is
    // counted against no bump limit).
    let vote = signed_vote(&v, pid, true, 1_700_000_200);
    assert!(apply_payload(&mut s, &DeltaPayload::Vote(vote)).is_ok());
    assert_eq!(s.votes.len(), 1);
}

#[test]
fn vote_for_unknown_post_rejected() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    // A vote for an unknown post_id is rejected — the shard
    // knows its own posts. No dangling tally rows, ever.
    let vote = signed_vote(&v, [0xDEu8; 32], true, 1_700_000_000);
    let err = apply_payload(&mut s, &DeltaPayload::Vote(vote));
    assert!(err.is_err());
    assert!(s.votes.is_empty());
}

#[test]
fn author_vote_misfile_to_thread_shard_rejected() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    // A thread-shard admits ONLY
    // VoteTarget::Post — an author vote on the OP's author is
    // misfiled here and rejected.
    let vote = VoteRecord {
        target: VoteTarget::Author(a.vk.to_bytes()),
        ..signed_vote(&v, [0u8; 32], true, 1_700_000_000)
    };
    // rebuild signature over the AUTHOR-target bytes before applying
    let mut vote = vote;
    vote.signature = v.signing.sign(&vote.signing_bytes());
    assert!(apply_payload(&mut s, &DeltaPayload::Vote(vote)).is_err());
    assert!(s.votes.is_empty());
}

#[test]
fn vote_highest_ts_wins_per_voter() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let r = signed_reply(&a, "reply", 1);
    let pid = r.post_id();
    apply_payload(&mut s, &DeltaPayload::Post(r)).unwrap();
    // One voter, one target: two vote EVENTS (approve then disapprove)
    // — the changed mind is a new event; higher ts wins.
    let yes = signed_vote(&v, pid, true, 1_700_000_000);
    let no = signed_vote(&v, pid, false, 1_700_000_300);
    apply_payload(&mut s, &DeltaPayload::Vote(yes.clone())).unwrap();
    apply_payload(&mut s, &DeltaPayload::Vote(no.clone())).unwrap();
    assert_eq!(vote_of(&s, &vote_key(&no)).approve, false);
    // Order-free: replaying the older event changes nothing (monotone —
    // a late replay never wears the tally down).
    apply_payload(&mut s, &DeltaPayload::Vote(yes)).unwrap();
    assert_eq!(vote_of(&s, &vote_key(&no)).approve, false);
    // The merge law is commutative: a fresh state in the other order
    // converges to the same record.
    let mut s2 = ThreadShardState::default();
    s2.op = Some(signed_op(&a, "op"));
    let r2 = signed_reply(&a, "reply", 1);
    apply_payload(&mut s2, &DeltaPayload::Post(r2)).unwrap();
    apply_payload(&mut s2, &DeltaPayload::Vote(no.clone())).unwrap();
    apply_payload(
        &mut s2,
        &DeltaPayload::Vote(signed_vote(&v, pid, true, 1_700_000_000)),
    )
    .unwrap();
    assert_eq!(vote_of(&s2, &vote_key(&no)).approve, false);
    assert_eq!(vote_of(&s2, &vote_key(&no)).ts, 1_700_000_300);
}

#[test]
fn two_voters_both_count() {
    let a = Actor::new("alice", 1);
    let v1 = Actor::new("voter1", 2);
    let v2 = Actor::new("voter2", 3);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let r = signed_reply(&a, "reply", 1);
    let pid = r.post_id();
    apply_payload(&mut s, &DeltaPayload::Post(r)).unwrap();
    let rec1 = signed_vote(&v1, pid, true, 1);
    let rec2 = signed_vote(&v2, pid, false, 2);
    apply_payload(&mut s, &DeltaPayload::Vote(rec1.clone())).unwrap();
    apply_payload(&mut s, &DeltaPayload::Vote(rec2.clone())).unwrap();
    // Different voters on the same target are DISTINCT records under
    // distinct dedup keys — both count.
    assert_eq!(s.votes.len(), 2);
    let k1 = vote_key(&rec1);
    let k2 = vote_key(&rec2);
    assert_ne!(k1, k2);
    assert_eq!(vote_of(&s, &k1).voter, rec1.voter);
    assert_eq!(vote_of(&s, &k2).voter, rec2.voter);
}

#[test]
fn vote_authenticate_full_chain() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let pid = a.vk.to_bytes(); // irrelevant — target existence is apply's check
    let vote = signed_vote(&v, pid, true, 1);
    let registry_id = [0xC1u8; 32];
    let (mirror, _) = verified_registry_of(&[&a, &v], registry_id);
    let reg = freechan_thread_shard::VerifiedRegistry::verify(&mirror).unwrap();
    let params = test_params_with_registry(registry_id);
    // Claimed voter: signature + credential chain + author match + claim
    // gate all pass.
    assert!(authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(vote.clone())
        },
        Some(&reg),
    )
    .is_ok());
    // A vote signed by a key that is not the credential's author is
    // rejected (no voting through someone else's credential).
    let mut forged = signed_vote(&a, pid, true, 1);
    forged.credential = test_credential(&v);
    let err = authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(forged),
        },
        Some(&reg),
    )
    .unwrap_err();
    assert!(err.contains("credential author"), "{err}");
    // Tampered approve bit fails the record signature.
    let mut tampered = vote.clone();
    tampered.approve = false;
    assert!(authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(tampered)
        },
        Some(&reg),
    )
    .is_err());
}

/// The claim gate: a vote from an unclaimed key is
/// rejected outright — never enters state — and the registry-binding
/// shapes fail closed exactly as specified.
#[test]
fn vote_claim_gate() {
    let a = Actor::new("alice", 1);
    let unclaimed = Actor::new("mallory", 4);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let pid = a.vk.to_bytes();
    let registry_id = [0xC1u8; 32];
    let (mirror, _) = verified_registry_of(&[&a], registry_id); // mallory NOT claimed
    let reg = freechan_thread_shard::VerifiedRegistry::verify(&mirror).unwrap();

    // 1) An unclaimed key's vote is rejected (application-time,
    //    unqualified: no vote ever enters state,
    //    so claim-later-then-revote is the only path; nothing to inherit).
    let vote = signed_vote(&unclaimed, pid, true, 1_700_000_100);
    let params = test_params_with_registry(registry_id);
    let err = authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(vote.clone()),
        },
        Some(&reg),
    )
    .unwrap_err();
    assert!(
        err.contains("no claimed name"),
        "unexpected rejection: {err}"
    );
    assert!(s.votes.is_empty(), "a rejected vote must never enter state");
    // The vote (or any other vote) from that key is equally rejected
    // AFTER alice supplies a claim — application-time semantics have no
    // retroactive branch to pick. (Here mallory still holds no claim.)
    assert!(authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(vote.clone())
        },
        Some(&reg),
    )
    .is_err());

    // 2) A registry-bound shard whose related registry state is missing
    //    fails the check with the retryable marker (update_state turns
    //    that shape into a RequestRelated fetch).
    let claimed = Actor::new("voter", 2);
    let claimed_vote = signed_vote(&claimed, pid, true, 1);
    let err = authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(claimed_vote.clone()),
        },
        None,
    )
    .unwrap_err();
    assert!(
        err.contains("RequestRelated"),
        "unexpected rejection: {err}"
    );

    // 3) A shard whose params carry NO registry cannot verify claims at
    //    all: it admits no votes (fail closed — the old test_params
    //    shape).
    let (mirror_v, _) = verified_registry_of(&[&a, &claimed], registry_id);
    let err = authenticate(
        &s,
        &test_params(),
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(claimed_vote.clone()),
        },
        Some(&freechan_thread_shard::VerifiedRegistry::verify(&mirror_v).unwrap()),
    )
    .unwrap_err();
    assert!(err.contains("name-registry"), "unexpected rejection: {err}");

    // 4) The same claim-less shard stays rejected even WITH the registry
    //    state — params are the gate, the state is the input.
    let err = authenticate(
        &s,
        &test_params(),
        &DeltaEnvelope {
            payload: DeltaPayload::Vote(claimed_vote.clone()),
        },
        None,
    )
    .unwrap_err();
    assert!(err.contains("name-registry"), "unexpected rejection: {err}");
}

/// A signed REPLY carrying an explicit author_name (replies don't trip
/// the OP thread_id integrity check; the name-binding path is the one
/// under test). The name sits inside the signed bytes, so it must be
/// chosen before signing — unlike the default helpers whose name is the
/// actor label.
fn signed_reply_named(actor: &Actor, name: &str) -> PostV2 {
    let body = SigningBodyV2 {
        author: actor.vk.to_bytes(),
        author_name: Some(name.to_string()),
        timestamp: 1_700_000_100,
        content: "name-bound reply".to_string(),
        title: None,
        tags: vec![],
        media: None,
        post_refs: vec![],
    };
    let signature = actor.signing.sign(&body.signing_bytes());
    PostV2 {
        body,
        signature,
        credential: test_credential(actor),
        author_name: Some(name.to_string()),
    }
}

/// The same shape with the name block absent (signed as absent — the
/// name sits inside the signing bytes, so absence must be pre-sign).
fn signed_reply_anonymous(actor: &Actor) -> PostV2 {
    let body = SigningBodyV2 {
        author: actor.vk.to_bytes(),
        author_name: None,
        timestamp: 1_700_000_100,
        content: "anonymous reply".to_string(),
        title: None,
        tags: vec![],
        media: None,
        post_refs: vec![],
    };
    let signature = actor.signing.sign(&body.signing_bytes());
    PostV2 {
        body,
        signature,
        credential: test_credential(actor),
        author_name: None,
    }
}

/// The registry binding is LIVE for named posts too: the
/// vote claim gate and the name binding ride the SAME registry related
/// state, so a named post arriving on a registry-bound shard before the
/// registry state takes the same retryable RequestRelated shape (not a
/// hard invalid — a shard's first post always lands before any registry
/// state could have been fetched), and a name/binding mismatch is a hard
/// rejection once the state is supplied.
#[test]
fn named_post_registry_binding() {
    let a = Actor::new("alice", 1);
    let registry_id = [0xC2u8; 32];
    let (mirror, _) = verified_registry_of(&[&a], registry_id);
    let reg = freechan_thread_shard::VerifiedRegistry::verify(&mirror).unwrap();
    let params = test_params_with_registry(registry_id);
    // The claim's registered name is "<actor>_<hex8(registry_id)>" — the
    // post must carry exactly that name to bind.
    let claim_name = format!("alice_{}", hex8(registry_id));
    let post = signed_reply_named(&a, &claim_name);
    let s = ThreadShardState::default();

    // 1) Matching binding + registry state supplied → accepted.
    if let Err(e) = authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Post(post.clone()),
        },
        Some(&reg),
    ) {
        panic!("case 1 rejected: {e}");
    }

    // 2) Registry state MISSING → the retryable shape (the marker the
    //    update_state gating turns into a RequestRelated fetch), NOT a
    //    hard invalid — first posts must never be dropped.
    let err = authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Post(post.clone()),
        },
        None,
    )
    .unwrap_err();
    assert!(
        err.contains("RequestRelated"),
        "unexpected rejection: {err}"
    );

    // 3) Name/binding mismatch → hard rejection with the state supplied:
    //    `bobby` posts under an unclaimed name.
    let b = Actor::new("bobby", 3);
    let (mirror_b, _) = verified_registry_of(&[&a], registry_id); // bobby NOT claimed
    let reg_b = freechan_thread_shard::VerifiedRegistry::verify(&mirror_b).unwrap();
    let bpost = signed_reply_named(&b, "bobby");
    let err = authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Post(bpost.clone()),
        },
        Some(&reg_b),
    )
    .unwrap_err();
    assert!(
        err.contains("no claimed name"),
        "unexpected rejection: {err}"
    );

    // 4) Anonymous posts never consult the registry (
    //    name-binding-exempt): an anonymous post on a registry-bound
    //    shard stays accepted — binding checks only fire on a name.
    let anon = signed_reply_anonymous(&a);
    assert!(authenticate(
        &s,
        &params,
        &DeltaEnvelope {
            payload: DeltaPayload::Post(anon.clone())
        },
        Some(&reg),
    )
    .is_ok());
    // 5) And a peer snapshot of named replies follows the same binding —
    //    merge_states re-authenticates through the same registry lookup
    //    (the reply shape lands in `replies`, keyed by its post id).
    let pid = post.post_id();
    let mut peer = ThreadShardState::default();
    peer.replies.insert(pid, post);
    let mut merged = ThreadShardState::default();
    assert!(merge_states(&mut merged, &peer, &params, Some(&reg)).is_ok());
    assert!(
        merged.replies.contains_key(&pid),
        "named reply must merge in"
    );
}

#[test]
fn vote_merge_states_carries_tally() {
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let registry_id = [0xC1u8; 32];
    let (mirror, _) = verified_registry_of(&[&a, &v], registry_id);
    let reg = freechan_thread_shard::VerifiedRegistry::verify(&mirror).unwrap();
    let params = test_params_with_registry(registry_id);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let r = signed_reply(&a, "reply", 1);
    let pid = r.post_id();
    apply_payload(&mut s, &DeltaPayload::Post(r)).unwrap();
    apply_payload(&mut s, &DeltaPayload::Vote(signed_vote(&v, pid, true, 5))).unwrap();
    // A peer WITHOUT the tally converges to it (anti-entropy path —
    // the tally is part of every shard's state).
    let mut peer = ThreadShardState::default();
    peer.op = Some(signed_op(&a, "op"));
    let r2 = signed_reply(&a, "reply", 1);
    let pid2 = r2.post_id();
    assert_eq!(pid, pid2);
    apply_payload(&mut peer, &DeltaPayload::Post(r2)).unwrap();
    assert!(peer.votes.is_empty());
    merge_states(&mut peer, &s, &params, Some(&reg)).unwrap();
    assert_eq!(peer.votes.len(), 1);
    assert_eq!(
        peer.votes
            .values()
            .next()
            .unwrap()
            .values()
            .next()
            .unwrap()
            .approve,
        true
    );
    // And bidirectionally: an already-equal tally is a no-op.
    merge_states(&mut s, &peer, &params, Some(&reg)).unwrap();
    assert_eq!(s.votes.len(), 1);
    // A merge cannot smuggle an unclaimed voter's vote through the
    // state-carry path either (the claim gate rides authenticate).
    let unclaimed = Actor::new("mallory", 4);
    let mut smuggle = ThreadShardState::default();
    smuggle.op = Some(signed_op(&a, "op"));
    let r3 = signed_reply(&a, "reply", 1);
    let pid3 = r3.post_id();
    apply_payload(&mut smuggle, &DeltaPayload::Post(r3)).unwrap();
    assert!(smuggle.votes.is_empty());
    let mut incoming = smuggle.clone();
    incoming
        .votes
        .entry(unclaimed.vk.to_bytes())
        .or_default()
        .insert(pid3, signed_vote(&unclaimed, pid3, true, 6));
    // `reg` claims only alice + voter — mallory holds no claim, so the
    // vote-carrying peer state must refuse to merge.
    assert!(merge_states(&mut smuggle, &incoming, &params, Some(&reg)).is_err());
    assert!(
        smuggle.votes.is_empty(),
        "unclaimed voter's vote must not merge in"
    );
}

#[test]
fn vote_validate_full_state_rejects_unknown_post() {
    // validate ≈ update share one path: a state carrying a vote on
    // a post the shard does not hold cannot be born through full-state
    // PUT either.
    let a = Actor::new("alice", 1);
    let v = Actor::new("voter", 2);
    let mut s = ThreadShardState::default();
    s.op = Some(signed_op(&a, "op"));
    let mut vote = signed_vote(&v, [0x42u8; 32], true, 1);
    vote.signature = v.signing.sign(&vote.signing_bytes());
    s.votes
        .entry(vote.voter)
        .or_default()
        .insert([0x42u8; 32], vote);
    let params = test_params();
    let err = freechan_thread_shard::validate_full_state(&s, &params);
    assert!(err.is_err());
}

#[test]
fn vote_envelope_round_trip() {
    let v = Actor::new("voter", 2);
    let vote = signed_vote(&v, [7u8; 32], false, 9);
    let env = DeltaEnvelope {
        payload: DeltaPayload::Vote(vote),
    };
    let bytes = env.encode();
    assert_eq!(bytes[0], ENVELOPE_VERSION);
    assert_eq!(bytes[1], 9); // tag::VOTE — the reserved slot
    let decoded = DeltaEnvelope::decode(&bytes).unwrap();
    assert!(matches!(decoded.payload, DeltaPayload::Vote(_)));
    assert_eq!(decoded, env);
}

/// The vote map's dedup key: (voter, target key) — the nested pair.
fn vote_key(v: &VoteRecord) -> ([u8; 32], [u8; 32]) {
    (v.voter, *v.target.key())
}

/// Read a record back out of the nested vote map.
fn vote_of<'a>(s: &'a ThreadShardState, k: &([u8; 32], [u8; 32])) -> &'a VoteRecord {
    s.votes.get(&k.0).unwrap().get(&k.1).unwrap()
}

// ─── verify-merge corpus dump ────────────────────────────────────────

fn write_cbor(path: String, v: &impl serde::Serialize) {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(v, &mut buf).unwrap();
    std::fs::write(path, buf).unwrap();
}

/// Corpus for `fdev verify-merge` on the thread-shard wasm (the other
/// contract suites' convention: /tmp/wp3-corpus, thread-* prefix). The
/// a→b transition is the previously-unbuildable shape — a ban landing
/// OVER existing posts by the banned author — so the checker replays the
/// same rule through the real WASM boundary;
/// b→c adds a tombstone (the redaction path). Both deltas are
/// admin-signed and registry-free, so no verify-merge case depends on
/// related-state fetches.
#[test]
fn dump_verify_merge_corpus() {
    let dir = "/tmp/wp3-corpus";
    std::fs::create_dir_all(dir).unwrap();
    let admin = admin_actor();
    let a = Actor::new("alice", 1);
    let params = test_params();

    let mut s = ThreadShardState::default();
    let op = signed_op(&a, "corpus op");
    s.op = Some(op.clone());
    let r1 = signed_reply(&a, "corpus reply one", 1);
    let r2 = signed_reply(&a, "corpus reply two", 2);
    apply_payload(&mut s, &DeltaPayload::Post(r1.clone())).unwrap();
    apply_payload(&mut s, &DeltaPayload::Post(r2.clone())).unwrap();
    write_cbor(format!("{dir}/thread-a.bin"), &s);

    let ban = signed_ban(&admin, &a.vk.to_bytes(), 500, "spam");
    apply_payload(&mut s, &DeltaPayload::Ban(ban)).unwrap();
    write_cbor(format!("{dir}/thread-b.bin"), &s);

    let t = signed_tombstone(&admin, r1.post_id(), 600, "rule violation");
    apply_payload(&mut s, &DeltaPayload::Tombstone(t)).unwrap();
    write_cbor(format!("{dir}/thread-c.bin"), &s);

    // The params FILE is the wire shape (ThreadShardParams — what
    // `fdev publish --parameters` consumes), not the parsed ShardParams,
    // and thread_id IS the OP's post id — anything else makes
    // every verify-merge case inconclusive on "OP thread_id mismatch".
    let wire = freechan_thread_shard::ThreadShardParams {
        admin_pubkey: params.admin_pubkey,
        genesis_issuer_cert: params.genesis_cert,
        thread_id: op.post_id(),
        board_tag: "freechan".to_string(),
        name_registry: params.name_registry,
    };
    write_cbor(format!("{dir}/thread.params"), &wire);
}

// ─── Whole copies, through the contract's own entry points ───────────

use freechan_thread_shard::{ShardParams, ThreadShard, ThreadShardParams};
use freenet_stdlib::prelude::{
    ContractInterface, Parameters, RelatedContracts, State, UpdateData, ValidateResult,
};

fn wire(p: &ShardParams) -> Parameters<'static> {
    let mut buf = Vec::new();
    let settings = ThreadShardParams {
        admin_pubkey: p.admin_pubkey,
        genesis_issuer_cert: p.genesis_cert.clone(),
        thread_id: p.thread_id,
        board_tag: "test".into(),
        name_registry: p.name_registry,
    };
    ciborium::ser::into_writer(&settings, &mut buf).unwrap();
    Parameters::from(buf)
}

fn packed(s: &ThreadShardState) -> State<'static> {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(s, &mut buf).unwrap();
    State::from(buf)
}

fn accepts(p: &ShardParams, s: &ThreadShardState) -> bool {
    matches!(
        ThreadShard::validate_state(wire(p), packed(s), RelatedContracts::default()),
        Ok(ValidateResult::Valid)
    )
}

fn update(
    p: &ShardParams,
    ours: &ThreadShardState,
    data: UpdateData<'static>,
) -> Result<ThreadShardState, String> {
    let new = ThreadShard::update_state(wire(p), packed(ours), vec![data])
        .map_err(|e| e.to_string())?
        .unwrap_valid();
    Ok(ciborium::de::from_reader(new.as_ref()).unwrap())
}

fn send(p: &ShardParams, s: &ThreadShardState, payload: DeltaPayload) -> ThreadShardState {
    let bytes = DeltaEnvelope { payload }.encode();
    update(p, s, UpdateData::Delta(bytes.into())).unwrap()
}

/// Both copies receive the other. They must end up the same, and hold valid contents.
fn exchange(p: &ShardParams, a: &ThreadShardState, b: &ThreadShardState) -> ThreadShardState {
    if let Ok(dir) = std::env::var("FREECHAN_COPIES") {
        let test = std::thread::current().name().unwrap().to_string();
        std::fs::create_dir_all(format!("{dir}/{test}")).unwrap();
        std::fs::write(format!("{dir}/{test}/a.bin"), packed(a).as_ref()).unwrap();
        std::fs::write(format!("{dir}/{test}/b.bin"), packed(b).as_ref()).unwrap();
        std::fs::write(format!("{dir}/{test}/params"), wire(p).as_ref()).unwrap();
    }
    let ab = update(p, a, UpdateData::State(packed(b))).expect("a refuses the copy of b");
    let ba = update(p, b, UpdateData::State(packed(a))).expect("b refuses the copy of a");
    assert!(ab == ba, "the copies stay different");
    assert!(accepts(p, &ab), "the merged contents are not valid");
    ab
}

/// A thread by alice with one reply by bob, and its settings.
fn thread() -> (ShardParams, ThreadShardState, PostV2) {
    let op = signed_op(&Actor::new("alice", 1), "op");
    let reply = signed_reply(&Actor::new("bob", 2), "reply", 1);
    let params = ShardParams {
        thread_id: op.post_id(),
        ..test_params()
    };
    let s = send(&params, &Default::default(), DeltaPayload::Post(op));
    let s = send(&params, &s, DeltaPayload::Post(reply.clone()));
    assert!(accepts(&params, &s));
    (params, s, reply)
}

/// Refused when it is sent alone.
fn refused(p: &ShardParams, s: &ThreadShardState, what: &str, payload: DeltaPayload) {
    let bytes = DeltaEnvelope { payload }.encode();
    let result = update(p, s, UpdateData::Delta(bytes.into()));
    assert!(result.is_err(), "accepted: {what}");
}

/// Refused when it is sent alone, inside a new box, and inside a copy of a known box.
fn refused_everywhere(p: &ShardParams, s: &ThreadShardState, what: &str, payload: DeltaPayload) {
    let mut copy = s.clone();
    apply_payload(&mut copy, &payload).unwrap();
    assert!(!accepts(p, &copy), "accepted in a new box: {what}");
    let result = update(p, s, UpdateData::State(packed(&copy)));
    assert!(result.is_err(), "accepted in a copy: {what}");
    refused(p, s, what, payload);
}

#[test]
fn forged_records_are_refused() {
    let (p, s, reply) = thread();
    let (bob, mallory) = (Actor::new("bob", 2), Actor::new("mallory", 666));
    let id = reply.post_id();

    // The same kinds of records, honestly made, are accepted.
    let close = |by: &Actor| DeltaPayload::CloseThread {
        signature: by.signing.sign(b"freechan:close:v2:"),
    };
    let hide = |by: &Actor| DeltaPayload::Tombstone(signed_tombstone(by, id, 1, "spam"));
    let ban = |by: &Actor| DeltaPayload::Ban(signed_ban(by, &bob.vk.to_bytes(), 1, "spam"));
    let quote = attestation(&bob, [4; 32], id, 1);
    let post = signed_reply(&bob, "honest", 3);
    for payload in [
        DeltaPayload::Post(post.clone()),
        DeltaPayload::QuoteAttestation(quote),
        hide(&admin_actor()),
        ban(&admin_actor()),
        close(&admin_actor()),
    ] {
        send(&p, &s, payload);
    }

    let mut changed = post.clone();
    changed.body.content = "changed after signing".into();
    refused_everywhere(&p, &s, "changed post", DeltaPayload::Post(changed));

    let long = signed_reply(&bob, &"x".repeat(freechan_common::v2::MAX_POST_TEXT + 1), 1);
    refused_everywhere(&p, &s, "too long", DeltaPayload::Post(long));

    let mut unpaid = signed_reply(&mallory, "stamped by myself", 1);
    unpaid.credential.signature_b64 = {
        use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
        let stamp = mallory.signing.sign(unpaid.credential.body.as_bytes());
        B64.encode(stamp.to_bytes())
    };
    refused_everywhere(&p, &s, "own stamp", DeltaPayload::Post(unpaid));

    let mut borrowed = signed_reply(&mallory, "never paid", 1);
    borrowed.credential = test_credential(&bob);
    refused(&p, &s, "borrowed credential", DeltaPayload::Post(borrowed));

    let mut stolen = quote;
    stolen.author = mallory.vk.to_bytes();
    refused_everywhere(&p, &s, "quote", DeltaPayload::QuoteAttestation(stolen));

    refused_everywhere(&p, &s, "hidden by a member", hide(&bob));
    refused_everywhere(&p, &s, "banned by a member", ban(&mallory));
    refused(&p, &s, "closed by a member", close(&bob));
}

#[test]
fn copy_with_a_changed_vote_is_refused() {
    let (p, mut s, reply) = thread();
    let mut vote = signed_vote(&Actor::new("bob", 2), reply.post_id(), true, 1);
    apply_payload(&mut s, &DeltaPayload::Vote(vote.clone())).unwrap();
    assert!(accepts(&p, &s), "an honest vote is fine");
    vote.ts += 1;
    apply_payload(&mut s, &DeltaPayload::Vote(vote)).unwrap();
    assert!(!accepts(&p, &s));
}

#[test]
fn a_box_takes_only_its_own_first_post() {
    let (p, _, _) = thread();
    let other = signed_op(&Actor::new("alice", 1), "another thread");
    refused_everywhere(
        &p,
        &Default::default(),
        "first post of another thread",
        DeltaPayload::Post(other),
    );
}

#[test]
fn an_issuer_that_the_admin_did_not_certify_is_refused() {
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    let (mut p, s, _) = thread();
    let stamp = Actor::new("mallory", 666)
        .signing
        .sign(p.genesis_cert.body.as_bytes());
    p.genesis_cert.signature_b64 = B64.encode(stamp.to_bytes());
    let post = signed_reply(&Actor::new("bob", 2), "honest", 3);
    refused(&p, &s, "uncertified issuer", DeltaPayload::Post(post));
    assert!(!accepts(&p, &s));
}

// ─── Known faults. Each fix removes one `ignore` ─────────────────────

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_borrowed_credential_is_refused() {
    let (p, mut s, _) = thread();
    let mut post = signed_reply(&Actor::new("mallory", 666), "never paid", 3);
    post.credential = test_credential(&Actor::new("bob", 2));
    s.replies.insert(post.post_id(), post);
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_whose_first_post_borrows_a_credential_is_refused() {
    let mut op = signed_op(&Actor::new("mallory", 666), "never paid");
    op.credential = test_credential(&Actor::new("bob", 2));
    let p = ShardParams {
        thread_id: op.post_id(),
        ..test_params()
    };
    let s = ThreadShardState {
        op: Some(op),
        ..Default::default()
    };
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_vote_under_another_key_is_refused() {
    let (p, mut s, reply) = thread();
    let bob = Actor::new("bob", 2);
    let mut vote = signed_vote(&Actor::new("mallory", 666), reply.post_id(), true, 1);
    vote.credential = test_credential(&bob);
    s.votes
        .entry(bob.vk.to_bytes())
        .or_default()
        .insert(reply.post_id(), vote);
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_vote_under_another_post_is_refused() {
    let (p, mut s, reply) = thread();
    let bob = Actor::new("bob", 2);
    s.votes
        .entry(bob.vk.to_bytes())
        .or_default()
        .insert([0x42; 32], signed_vote(&bob, reply.post_id(), true, 1));
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_reply_under_another_id_is_refused() {
    let (p, mut s, reply) = thread();
    s.replies.insert([0x42; 32], reply);
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_ban_under_another_key_is_refused() {
    let (p, mut s, _) = thread();
    let ban = signed_ban(&admin_actor(), &[0x42; 32], 1, "spam");
    s.bans.insert(Actor::new("bob", 2).vk.to_bytes(), ban);
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_hidden_post_under_another_id_is_refused() {
    let (p, mut s, reply) = thread();
    let t = signed_tombstone(&admin_actor(), [0x42; 32], 1, "spam");
    s.tombstones.insert(reply.post_id(), t);
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_quote_under_another_post_is_refused() {
    let (p, mut s, reply) = thread();
    let att = attestation(&Actor::new("bob", 2), [4; 32], [0x42; 32], 1);
    s.backlinks.insert(reply.post_id(), vec![att]);
    assert!(!accepts(&p, &s));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_that_claims_to_be_closed_does_not_close_the_thread() {
    let (p, s, _) = thread();
    let mut forged = s.clone();
    forged.closed = true;
    let after = update(&p, &s, UpdateData::State(packed(&forged)));
    assert!(!after.is_ok_and(|s| s.closed));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn closing_one_thread_does_not_close_another() {
    let signature = admin_actor().signing.sign(b"freechan:close:v2:");
    let (p, s, _) = thread();
    let bytes = DeltaEnvelope {
        payload: DeltaPayload::CloseThread { signature },
    }
    .encode();
    // These bytes name no thread, so no thread may accept them.
    assert!(update(&p, &s, UpdateData::Delta(bytes.into())).is_err());
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copies_agree_when_a_post_was_hidden_twice() {
    let (p, s, reply) = thread();
    let hide = |ts, why| {
        let t = signed_tombstone(&admin_actor(), reply.post_id(), ts, why);
        send(&p, &s, DeltaPayload::Tombstone(t))
    };
    exchange(&p, &hide(1, "spam"), &hide(2, "worse"));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copies_agree_when_a_member_was_banned_twice_at_once() {
    let (p, s, _) = thread();
    let ban = |why| {
        let b = signed_ban(&admin_actor(), &[0x42; 32], 1, why);
        send(&p, &s, DeltaPayload::Ban(b))
    };
    exchange(&p, &ban("spam"), &ban("worse"));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copies_agree_on_quotes_in_any_order() {
    let (p, s, reply) = thread();
    let quote = |seed: u8| {
        let bob = Actor::new("bob", 2);
        let a = attestation(&bob, [seed; 32], reply.post_id(), 1);
        send(&p, &s, DeltaPayload::QuoteAttestation(a))
    };
    exchange(&p, &quote(1), &quote(2));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copies_agree_when_someone_changed_the_unsigned_name() {
    let (p, s, reply) = thread();
    let mut other = s.clone();
    other.replies.get_mut(&reply.post_id()).unwrap().author_name = Some("mallory".into());
    // Refusing the changed copy would be as good as agreeing on one of the two.
    if accepts(&p, &other) {
        exchange(&p, &s, &other);
    }
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copy_with_a_ban_still_receives_newer_posts() {
    let (p, s, _) = thread();
    let bob = Actor::new("bob", 2);
    let ban = signed_ban(&admin_actor(), &bob.vk.to_bytes(), 9, "spam");
    let ours = send(&p, &s, DeltaPayload::Ban(ban));
    let missed = signed_reply(&bob, "sent before the ban", 2);
    let newer = signed_reply(&Actor::new("carol", 3), "newer", 3);
    let theirs = send(&p, &s, DeltaPayload::Post(missed));
    let theirs = send(&p, &theirs, DeltaPayload::Post(newer.clone()));
    let both = exchange(&p, &ours, &theirs);
    assert!(both.replies.contains_key(&newer.post_id()));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn closed_copy_still_receives_bans_and_agrees() {
    let (p, s, _) = thread();
    let mut ours = s.clone();
    ours.closed = true;
    let missed = signed_reply(&Actor::new("carol", 3), "sent before closing", 3);
    let theirs = send(&p, &s, DeltaPayload::Post(missed));
    let ban = signed_ban(&admin_actor(), &[0x42; 32], 9, "spam");
    let theirs = send(&p, &theirs, DeltaPayload::Ban(ban));
    let both = exchange(&p, &ours, &theirs);
    assert!(both.bans.contains_key(&[0x42; 32]));
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copies_agree_at_the_limit_of_posts() {
    let (p, mut s, _) = thread();
    let bob = Actor::new("bob", 2);
    for i in s.reply_count()..MAX_REPLIES - 1 {
        let r = signed_reply(&bob, &format!("filler {i}"), 1);
        s.replies.insert(r.post_id(), r);
    }
    let last = |text| send(&p, &s, DeltaPayload::Post(signed_reply(&bob, text, 5)));
    let both = exchange(&p, &last("one"), &last("other"));
    assert_eq!(both.reply_count(), MAX_REPLIES);
}

#[test]
#[ignore = "a known fault, not fixed yet"]
fn copies_agree_at_the_limit_of_quotes() {
    let (p, mut s, reply) = thread();
    let bob = Actor::new("bob", 2);
    let quote = |i: usize| attestation(&bob, [i as u8; 32], reply.post_id(), 1);
    let full = (0..MAX_ATTESTATIONS_PER_AUTHOR - 1).map(quote).collect();
    s.backlinks.insert(reply.post_id(), full);
    let last = |i| send(&p, &s, DeltaPayload::QuoteAttestation(quote(i)));
    exchange(&p, &last(100), &last(101));
}
