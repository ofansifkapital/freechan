//! Tests of the thread contract. They use only what Freenet itself calls.
//!
//! With FREECHAN_COPIES set to a folder, the copies that must agree are also written there,
//! for `fdev verify-merge`.

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use ed25519_dalek::{Signature, Signer, SigningKey};
use freechan_common::v2::*;
use freechan_common::{IssuerCert, SkeletonKeyCredential};
use freechan_thread_shard::*;
use freenet_stdlib::prelude::{
    ContractInstanceId, ContractInterface, Parameters, RelatedContracts, State, StateSummary,
    UpdateData, UpdateModification, ValidateResult,
};

type Shard = ThreadShardState;

// ─── Making records ──────────────────────────────────────────────────

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}
fn id_of(k: &SigningKey) -> [u8; 32] {
    k.verifying_key().to_bytes()
}
fn admin() -> SigningKey {
    key(1)
}
fn issuer() -> SigningKey {
    key(2)
}
fn alice() -> SigningKey {
    key(10)
}
fn bob() -> SigningKey {
    key(11)
}
fn carol() -> SigningKey {
    key(12)
}
/// Never bought a key.
fn mallory() -> SigningKey {
    key(66)
}
const UNSIGNED: [u8; 64] = [0; 64];

fn stamp(by: &SigningKey, body: String) -> (String, String) {
    let signature = B64.encode(by.sign(body.as_bytes()).to_bytes());
    (body, signature)
}

fn credential_by(issuer: &SigningKey, member: &SigningKey) -> SkeletonKeyCredential {
    let body = format!("Version: 1\nAuthor: {}\n", B64.encode(id_of(member)));
    let (body, signature_b64) = stamp(issuer, body);
    SkeletonKeyCredential {
        body,
        signature_b64,
    }
}

fn credential(member: &SigningKey) -> SkeletonKeyCredential {
    credential_by(&issuer(), member)
}

fn signed(
    by: &SigningKey,
    thread: Option<[u8; 32]>,
    change: impl FnOnce(&mut SigningBodyV2),
) -> PostV2 {
    let mut body = SigningBodyV2 {
        thread_id: thread,
        author: id_of(by),
        author_name: None,
        timestamp: 100,
        content: "text".into(),
        title: None,
        tags: vec![],
        media: None,
        post_refs: vec![],
    };
    change(&mut body);
    PostV2 {
        signature: by.sign(&body.signing_bytes()),
        credential: credential(by),
        body,
    }
}

fn first_post(by: &SigningKey, text: &str) -> PostV2 {
    signed(by, None, |b| {
        b.content = text.into();
        b.title = Some("title".into());
        b.tags = vec!["tag".into()];
    })
}

/// A reply in the thread that `thread()` makes.
fn post_with(by: &SigningKey, change: impl FnOnce(&mut SigningBodyV2)) -> PostV2 {
    let here = first_post(&alice(), "first").post_id();
    signed(by, Some(here), change)
}

fn post(by: &SigningKey, text: &str, timestamp: i64) -> PostV2 {
    post_with(by, |b| {
        b.content = text.into();
        b.timestamp = timestamp;
    })
}

fn vote(by: &SigningKey, post: &PostV2, approve: bool, ts: i64) -> VoteRecord {
    let mut v = VoteRecord {
        voter: id_of(by),
        target: VoteTarget::Post(post.post_id()),
        approve,
        ts,
        signature: Signature::from_bytes(&UNSIGNED),
        credential: credential(by),
    };
    v.signature = by.sign(&v.signing_bytes());
    v
}

fn quote(by: &SigningKey, source: u8, target: &PostV2, timestamp: i64) -> QuoteAttestation {
    let mut q = QuoteAttestation {
        source_post_id: [source; 32],
        source_thread_id: [7; 32],
        target_post_id: target.post_id(),
        author: id_of(by),
        timestamp,
        signature: Signature::from_bytes(&UNSIGNED),
        credential: credential(by),
    };
    q.signature = by.sign(&q.signing_bytes());
    q
}

fn ban(by: &SigningKey, member: &SigningKey, timestamp: i64, reason: &str) -> BanRecord {
    let mut b = BanRecord {
        author: id_of(member),
        timestamp,
        reason: reason.into(),
        signature: Signature::from_bytes(&UNSIGNED),
    };
    b.signature = by.sign(&b.signing_bytes());
    b
}

fn hide(by: &SigningKey, post: &PostV2, timestamp: i64, reason: &str) -> TombstoneRecordV2 {
    let mut t = TombstoneRecordV2 {
        post_id: post.post_id(),
        timestamp,
        reason: reason.into(),
        signature: Signature::from_bytes(&UNSIGNED),
    };
    t.signature = by.sign(&t.signing_bytes());
    t
}

fn close(by: &SigningKey, thread: &[u8; 32], timestamp: i64, kept: &[&PostV2]) -> CloseRecord {
    let mut c = CloseRecord {
        kept: kept.iter().map(|p| p.post_id()).collect(),
        timestamp,
        signature: Signature::from_bytes(&UNSIGNED),
    };
    c.signature = by.sign(&c.signing_bytes(thread));
    c
}

// ─── Using the contract ──────────────────────────────────────────────

fn settings(op: &PostV2) -> ThreadShardParams {
    let body = format!("Version: 1\nIssuer: {}\n", B64.encode(id_of(&issuer())));
    let (body, signature_b64) = stamp(&admin(), body);
    ThreadShardParams {
        admin_pubkey: id_of(&admin()),
        genesis_issuer_cert: IssuerCert {
            body,
            signature_b64,
        },
        thread_id: op.post_id(),
        board_tag: "test".into(),
        name_registry: Some(NAMES),
    }
}

fn cbor(v: &impl serde::Serialize) -> Vec<u8> {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(v, &mut buf).unwrap();
    buf
}

const NAMES: [u8; 32] = [0xC1; 32];

/// Alice, Bob and Carol claimed names, and so did Mallory, who has no credential.
fn names() -> NameRegistryMirror {
    let claim = |(k, name): (SigningKey, &str)| {
        let mut body = b"freechan:claimname:v1:".to_vec();
        body.extend_from_slice(&id_of(&k));
        body.extend_from_slice(name.as_bytes());
        body.extend_from_slice(&5i64.to_le_bytes());
        let claim = NameClaimMirror {
            author: id_of(&k),
            name: name.into(),
            ts: 5,
            signature: k.sign(&body),
        };
        (id_of(&k), claim)
    };
    let members = [
        (alice(), "alice"),
        (bob(), "bob"),
        (carol(), "carol"),
        (mallory(), "mallory"),
    ];
    NameRegistryMirror {
        claims: members.into_iter().map(claim).collect(),
    }
}

fn names_from(address: [u8; 32], names: &NameRegistryMirror) -> UpdateData<'static> {
    UpdateData::RelatedState {
        related_to: ContractInstanceId::new(address),
        state: State::from(cbor(names)),
    }
}

fn update(
    p: &ThreadShardParams,
    s: &Shard,
    data: Vec<UpdateData<'static>>,
) -> Result<UpdateModification<'static>, String> {
    ThreadShard::update_state(Parameters::from(cbor(p)), State::from(cbor(s)), data)
        .map_err(|e| e.to_string())
}

fn updated(
    p: &ThreadShardParams,
    s: &Shard,
    mut data: Vec<UpdateData<'static>>,
) -> Result<Shard, String> {
    if p.name_registry.is_some() {
        data.push(names_from(NAMES, &names()));
    }
    let new = update(p, s, data)?.unwrap_valid();
    Ok(ciborium::de::from_reader(new.as_ref()).unwrap())
}

fn change(payload: DeltaPayload) -> UpdateData<'static> {
    UpdateData::Delta(DeltaEnvelope { payload }.encode().into())
}

fn copy(s: &Shard) -> UpdateData<'static> {
    UpdateData::State(State::from(cbor(s)))
}

fn send(p: &ThreadShardParams, s: &Shard, payload: DeltaPayload) -> Shard {
    let new = updated(p, s, vec![change(payload)]).unwrap();
    assert!(
        accepts(p, &new),
        "an update left contents that are not valid"
    );
    new
}

fn merge(p: &ThreadShardParams, ours: &Shard, theirs: &Shard) -> Shard {
    let new = updated(p, ours, vec![copy(theirs)]).expect("one copy refuses the other");
    assert!(accepts(p, &new), "a merge left contents that are not valid");
    new
}

fn accepts(p: &ThreadShardParams, s: &Shard) -> bool {
    matches!(
        ThreadShard::validate_state(
            Parameters::from(cbor(p)),
            State::from(cbor(s)),
            RelatedContracts::default()
        ),
        Ok(ValidateResult::Valid)
    )
}

/// The copies receive each other, and must end up the same. Repeating it changes nothing.
fn exchange(p: &ThreadShardParams, a: &Shard, b: &Shard) -> Shard {
    save(p, &[a, b]);
    let both = merge(p, a, b);
    assert!(both == merge(p, b, a), "the copies stay different");
    for s in [a, b, &both] {
        assert!(both == merge(p, &both, s), "merging again changes it");
    }
    both
}

fn save(p: &ThreadShardParams, copies: &[&Shard]) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let Ok(dir) = std::env::var("FREECHAN_COPIES") else {
        return;
    };
    // Votes and names need the names contract, which the checker does not have.
    let mut copies: Vec<Shard> = copies.iter().map(|s| (*s).clone()).collect();
    copies.iter_mut().for_each(|s| s.votes.clear());
    if copies.iter().all(|s| *s == copies[0]) {
        return;
    }
    let p = ThreadShardParams {
        name_registry: None,
        ..p.clone()
    };
    let test = std::thread::current().name().unwrap().to_string();
    let dir = format!("{dir}/{test}-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(format!("{dir}/params"), cbor(&p)).unwrap();
    for (i, s) in copies.iter().enumerate() {
        std::fs::write(format!("{dir}/{i}.bin"), cbor(s)).unwrap();
    }
}

/// A thread by Alice with one reply by Bob.
fn thread() -> (ThreadShardParams, Shard, PostV2) {
    let op = first_post(&alice(), "first");
    let p = settings(&op);
    let reply = post(&bob(), "reply", 101);
    let s = send(&p, &Shard::default(), DeltaPayload::Post(op));
    let s = send(&p, &s, DeltaPayload::Post(reply.clone()));
    assert_eq!((s.op.is_some(), s.replies.len()), (true, 1));
    (p, s, reply)
}

// ─── Forgeries ───────────────────────────────────────────────────────

/// Files a record in a copy without any check, as a cheat would.
fn slip_in(s: &Shard, payload: DeltaPayload) -> Shard {
    let mut s = s.clone();
    match payload {
        DeltaPayload::Post(p) if p.is_op() => s.op = Some(p),
        DeltaPayload::Post(p) => drop(s.replies.insert(p.post_id(), p)),
        DeltaPayload::QuoteAttestation(q) => {
            let key = (q.target_post_id, q.source_post_id, q.author);
            s.quotes.insert(key, q);
        }
        DeltaPayload::Tombstone(t) => drop(s.tombstones.insert(t.post_id, t)),
        DeltaPayload::Ban(b) => drop(s.bans.insert(b.author, b)),
        DeltaPayload::CloseThread(c) => s.closed = Some(c),
        DeltaPayload::Vote(v) => drop(s.votes.insert((v.voter, *v.target.key()), v)),
        other => panic!("{other:?}"),
    }
    s
}

/// Refused alone, in a copy of a known box, and in a new box.
fn refused(p: &ThreadShardParams, s: &Shard, what: &str, payload: DeltaPayload) {
    let cheat = slip_in(s, payload.clone());
    assert!(!accepts(p, &cheat), "accepted in a new box: {what}");
    let result = updated(p, s, vec![copy(&cheat)]);
    assert!(result.is_err(), "accepted in a copy: {what}");
    let result = updated(p, s, vec![change(payload)]);
    assert!(result.is_err(), "accepted alone: {what}");
}

#[test]
fn honest_records_are_accepted() {
    let (p, s, reply) = thread();
    let thread = p.thread_id;
    for payload in [
        DeltaPayload::Post(post(&carol(), &"x".repeat(MAX_POST_TEXT), 1)),
        DeltaPayload::QuoteAttestation(quote(&carol(), 1, &reply, 1)),
        DeltaPayload::Vote(vote(&carol(), &reply, true, 1)),
        DeltaPayload::Tombstone(hide(&admin(), &reply, 1, &"x".repeat(256))),
        DeltaPayload::Ban(ban(&admin(), &carol(), 1, &"x".repeat(256))),
        DeltaPayload::CloseThread(close(&admin(), &thread, 1, &[&reply])),
    ] {
        let sent = send(&p, &s, payload.clone());
        assert!(sent == slip_in(&s, payload.clone()), "{payload:?}");
        assert!(sent == merge(&p, &s, &sent), "{payload:?}");
        assert!(sent == send(&p, &sent, payload), "sending twice changes it");
    }
}

#[test]
fn forged_records_are_refused() {
    let (p, s, reply) = thread();
    let (thread, bob, mallory) = (p.thread_id, bob(), mallory());

    // Changed after signing.
    let mut x = post(&bob, "honest", 1);
    x.body.content = "changed".into();
    refused(&p, &s, "post", DeltaPayload::Post(x));
    let mut x = vote(&bob, &reply, true, 1);
    x.approve = false;
    refused(&p, &s, "vote", DeltaPayload::Vote(x));
    let mut x = quote(&bob, 1, &reply, 1);
    x.timestamp = 2;
    refused(&p, &s, "quote", DeltaPayload::QuoteAttestation(x));

    // No credential, or somebody else's.
    for (what, bad) in [
        ("own stamp", credential_by(&mallory, &mallory)),
        ("borrowed credential", credential(&bob)),
    ] {
        let mut x = post(&mallory, "never paid", 1);
        x.credential = bad.clone();
        refused(&p, &s, what, DeltaPayload::Post(x));
        let mut x = vote(&mallory, &reply, true, 1);
        x.credential = bad.clone();
        refused(&p, &s, what, DeltaPayload::Vote(x));
        let mut x = quote(&mallory, 1, &reply, 1);
        x.credential = bad.clone();
        refused(&p, &s, what, DeltaPayload::QuoteAttestation(x));
        let mut op = first_post(&mallory, "never paid");
        op.credential = bad;
        let (p, empty) = (settings(&op), Shard::default());
        refused(&p, &empty, what, DeltaPayload::Post(op));
    }

    // Not signed by the admin, or not for this thread.
    let x = hide(&bob, &reply, 1, "spam");
    refused(&p, &s, "hidden by a member", DeltaPayload::Tombstone(x));
    let x = ban(&bob, &alice(), 1, "spam");
    refused(&p, &s, "banned by a member", DeltaPayload::Ban(x));
    let x = close(&bob, &thread, 1, &[]);
    refused(&p, &s, "closed by a member", DeltaPayload::CloseThread(x));
    let x = close(&admin(), &[7; 32], 1, &[]);
    refused(&p, &s, "closes another", DeltaPayload::CloseThread(x));
    let mut x = close(&admin(), &thread, 1, &[&reply]);
    x.kept.clear();
    refused(&p, &s, "changed closing", DeltaPayload::CloseThread(x));

    // From another thread, where it is honest.
    let x = signed(&bob, Some([7; 32]), |_| ());
    refused(&p, &s, "reply from elsewhere", DeltaPayload::Post(x));
    let x = post_with(&bob, |b| b.title = Some("title".into()));
    refused(&p, &s, "reply with a title", DeltaPayload::Post(x));

    // Padded, where nobody signed.
    let mut x = post(&bob, "honest", 1);
    x.credential.signature_b64.push(' ');
    refused(&p, &s, "padded", DeltaPayload::Post(x));

    // Over a limit, or not for a thread at all.
    let x = post(&bob, &"x".repeat(MAX_POST_TEXT + 1), 1);
    refused(&p, &s, "too long", DeltaPayload::Post(x));
    let x = post_with(&bob, |b| b.tags = vec!["x".repeat(MAX_TAG_LEN + 1)]);
    refused(&p, &s, "long tag", DeltaPayload::Post(x));
    let x = hide(&admin(), &reply, 1, &"x".repeat(257));
    refused(&p, &s, "long reason", DeltaPayload::Tombstone(x));
    let x = ban(&admin(), &bob, 1, &"x".repeat(257));
    refused(&p, &s, "long reason", DeltaPayload::Ban(x));
    let mut x = vote(&bob, &reply, true, 1);
    x.target = VoteTarget::Author(reply.post_id());
    x.signature = bob.sign(&x.signing_bytes());
    refused(&p, &s, "vote on a member", DeltaPayload::Vote(x));
}

#[test]
fn a_box_takes_only_its_own_first_post() {
    let (p, s, _) = thread();
    let other = DeltaPayload::Post(first_post(&alice(), "another thread"));
    refused(&p, &s, "a second one", other.clone());
    refused(&p, &Shard::default(), "in an empty box", other);
}

#[test]
fn an_issuer_without_the_signature_of_the_admin_is_refused() {
    let (mut p, s, reply) = thread();
    let (_, signature) = stamp(&mallory(), p.genesis_issuer_cert.body.clone());
    p.genesis_issuer_cert.signature_b64 = signature;
    let honest = DeltaPayload::Vote(vote(&carol(), &reply, true, 1));
    refused(&p, &s, "uncertified issuer", honest);
}

/// Each record is honest, but filed as if it were about something else.
#[test]
fn records_filed_in_the_wrong_place_are_refused() {
    let (p, s, reply) = thread();
    let (r, b, c) = (reply.post_id(), id_of(&bob()), id_of(&carol()));
    let v = vote(&bob(), &reply, true, 1);
    let q = quote(&bob(), 1, &reply, 1);
    let cheats: [(&str, &dyn Fn(&mut Shard)); 11] = [
        ("reply", &|s| drop(s.replies.insert([9; 32], reply.clone()))),
        ("first post as a reply", &|s| {
            s.replies.insert(p.thread_id, s.op.clone().unwrap());
        }),
        ("reply as the first post", &|s| s.op = Some(reply.clone())),
        ("voter", &|s| drop(s.votes.insert((c, r), v.clone()))),
        ("vote", &|s| {
            s.votes.insert((b, p.thread_id), v.clone());
        }),
        ("quoted post", &|s| {
            s.quotes.insert((p.thread_id, [1; 32], b), q.clone());
        }),
        ("quoting post", &|s| {
            s.quotes.insert((r, [2; 32], b), q.clone());
        }),
        ("quoting author", &|s| {
            s.quotes.insert((r, [1; 32], c), q.clone());
        }),
        ("ban", &|s| {
            s.bans.insert(c, ban(&admin(), &mallory(), 1, "spam"));
        }),
        ("hidden post", &|s| {
            let t = hide(&admin(), &post(&carol(), "bad", 1), 1, "spam");
            s.tombstones.insert(r, t);
        }),
        ("note", &|s| {
            s.closed = Some(close(&admin(), &[7; 32], 1, &[]))
        }),
    ];
    for (what, cheat) in cheats {
        let mut bad = s.clone();
        cheat(&mut bad);
        assert!(!accepts(&p, &bad), "accepted in a new box: {what}");
        assert!(updated(&p, &s, vec![copy(&bad)]).is_err(), "copy: {what}");
    }
}

#[test]
fn a_new_box_with_anything_that_is_not_allowed_is_refused() {
    let (p, s, reply) = thread();
    let mut banned = s.clone();
    let b = ban(&admin(), &bob(), 1, "spam");
    banned.bans.insert(id_of(&bob()), b);
    assert!(!accepts(&p, &banned));
    let mut closed = s.clone();
    closed.closed = Some(close(&admin(), &p.thread_id, 1, &[]));
    assert!(!accepts(&p, &closed));
    let mut stray = s.clone();
    let v = vote(&bob(), &reply, true, 1);
    stray.votes.insert((v.voter, reply.post_id()), v);
    assert!(accepts(&p, &stray));
    stray.replies.clear();
    assert!(!accepts(&p, &stray));
    let mut rubbish = cbor(&s);
    rubbish.push(0);
    let valid = ThreadShard::validate_state(
        Parameters::from(cbor(&p)),
        State::from(rubbish),
        RelatedContracts::default(),
    );
    assert!(valid.is_err());
}

// ─── Bans ────────────────────────────────────────────────────────────

#[test]
fn a_ban_removes_all_that_the_member_did_and_nothing_else() {
    let (p, s, reply) = thread();
    let kept = post(&carol(), "stays", 102);
    let op = s.op.clone().unwrap();
    let before = [
        DeltaPayload::Post(kept.clone()),
        DeltaPayload::Vote(vote(&bob(), &kept, true, 1)),
        DeltaPayload::Vote(vote(&carol(), &reply, true, 1)),
        DeltaPayload::Vote(vote(&carol(), &op, true, 1)),
        DeltaPayload::QuoteAttestation(quote(&bob(), 1, &kept, 1)),
        DeltaPayload::QuoteAttestation(quote(&carol(), 2, &kept, 1)),
    ];
    let s = before.into_iter().fold(s, |s, x| send(&p, &s, x));
    assert_eq!((s.votes.len(), s.quotes.len()), (3, 2));

    let s = send(&p, &s, DeltaPayload::Ban(ban(&admin(), &bob(), 9, "spam")));
    assert_eq!(s.op.as_ref(), Some(&op));
    assert_eq!(s.replies.values().collect::<Vec<_>>(), [&kept]);
    let votes: Vec<_> = s.votes.keys().copied().collect();
    assert_eq!(votes, [(id_of(&carol()), op.post_id())]);
    assert!(s.quotes.values().all(|q| q.author == id_of(&carol())));
    assert_eq!(s.quotes.len(), 1);

    // Nothing gets in afterwards, whatever its date.
    for late in [
        DeltaPayload::Post(post(&bob(), "false date", 1)),
        DeltaPayload::Vote(vote(&bob(), &kept, true, 1)),
        DeltaPayload::QuoteAttestation(quote(&bob(), 3, &kept, 1)),
    ] {
        assert!(send(&p, &s, late) == s);
    }
}

#[test]
fn the_first_post_of_a_banned_member_stays() {
    let (p, s, reply) = thread();
    let b = ban(&admin(), &alice(), 9, "spam");
    let after = send(&p, &s, DeltaPayload::Ban(b.clone()));
    assert_eq!(after.op, s.op);
    assert!(after.replies.contains_key(&reply.post_id()));
    // Also when the ban arrives first.
    let early = send(&p, &Shard::default(), DeltaPayload::Ban(b));
    assert!(exchange(&p, &early, &s) == after);
}

#[test]
fn a_copy_with_a_ban_still_receives_newer_posts() {
    let (p, s, _) = thread();
    let ours = send(&p, &s, DeltaPayload::Ban(ban(&admin(), &bob(), 9, "spam")));
    let newer = post(&carol(), "newer", 103);
    let missed = DeltaPayload::Post(post(&bob(), "missed", 102));
    let theirs = send(&p, &send(&p, &s, missed), DeltaPayload::Post(newer.clone()));
    let both = exchange(&p, &ours, &theirs);
    assert_eq!(both.replies.into_values().collect::<Vec<_>>(), [newer]);
}

// ─── Closing ─────────────────────────────────────────────────────────

#[test]
fn a_closed_thread_keeps_what_the_admin_kept() {
    let (p, s, reply) = thread();
    let closing = close(&admin(), &p.thread_id, 1, &[&reply]);
    let ours = send(&p, &s, DeltaPayload::CloseThread(closing));
    let late = post(&carol(), "late", 50);
    assert!(send(&p, &ours, DeltaPayload::Post(late.clone())) == ours);

    // A copy that missed the closing is not refused, and what else it has arrives.
    let theirs = send(&p, &s, DeltaPayload::Post(late));
    let b = ban(&admin(), &mallory(), 1, "spam");
    let theirs = send(&p, &theirs, DeltaPayload::Ban(b));
    let both = exchange(&p, &ours, &theirs);
    assert!(both.closed.is_some() && both.bans.len() == 1);
    assert_eq!(both.replies, s.replies);

    // Votes go on.
    let v = DeltaPayload::Vote(vote(&carol(), &reply, true, 1));
    assert_eq!(send(&p, &both, v).votes.len(), 1);

    // The admin may correct the list, and an old copy does not undo it.
    let newer = close(&admin(), &p.thread_id, 2, &[]);
    let corrected = send(&p, &both, DeltaPayload::CloseThread(newer));
    assert!(corrected.replies.is_empty());
    assert!(exchange(&p, &corrected, &both) == corrected);
}

// ─── Two records for the same thing ──────────────────────────────────

#[test]
fn copies_agree_when_the_admin_did_something_twice() {
    let (p, s, reply) = thread();
    let banned = |ts, why| send(&p, &s, DeltaPayload::Ban(ban(&admin(), &carol(), ts, why)));
    let hidden = |ts, why| {
        let t = hide(&admin(), &reply, ts, why);
        send(&p, &s, DeltaPayload::Tombstone(t))
    };
    let member = id_of(&carol());
    let both = exchange(&p, &banned(1, "b"), &banned(2, "a"));
    assert_eq!(both.bans[&member].timestamp, 2);
    let both = exchange(&p, &banned(1, "a"), &banned(2, "b"));
    assert_eq!(both.bans[&member].timestamp, 2);
    exchange(&p, &banned(1, "a"), &banned(1, "b"));
    let both = exchange(&p, &hidden(1, "b"), &hidden(2, "a"));
    assert_eq!(both.tombstones[&reply.post_id()].timestamp, 2);
    let both = exchange(&p, &hidden(1, "a"), &hidden(2, "b"));
    assert_eq!(both.tombstones[&reply.post_id()].timestamp, 2);
    exchange(&p, &hidden(1, "a"), &hidden(1, "b"));
}

/// The issuer may have stamped one member twice.
#[test]
fn copies_agree_when_a_member_has_two_credentials() {
    let (p, s, reply) = thread();
    let body = format!("Version: 1\nAuthor: {}\nAgain\n", B64.encode(id_of(&bob())));
    let (body, signature_b64) = stamp(&issuer(), body);
    let again = SkeletonKeyCredential {
        body,
        signature_b64,
    };
    let op = first_post(&bob(), "by bob");
    let mut other_op = op.clone();
    other_op.credential = again.clone();
    let box_of = |op: &PostV2| {
        let empty = Shard::default();
        send(&settings(op), &empty, DeltaPayload::Post(op.clone()))
    };
    exchange(&settings(&op), &box_of(&op), &box_of(&other_op));

    let mut other = s.clone();
    let id = reply.post_id();
    other.replies.get_mut(&id).unwrap().credential = again.clone();
    exchange(&p, &s, &other);

    let v = vote(&bob(), &reply, true, 1);
    let mut w = v.clone();
    w.credential = again.clone();
    let [a, b] = [v, w].map(|v| send(&p, &s, DeltaPayload::Vote(v)));
    exchange(&p, &a, &b);

    let q = quote(&bob(), 1, &reply, 1);
    let mut r = q.clone();
    r.credential = again;
    let [a, b] = [q, r].map(|q| send(&p, &s, DeltaPayload::QuoteAttestation(q)));
    exchange(&p, &a, &b);
}

#[test]
fn the_newest_vote_of_each_member_counts() {
    let (p, s, reply) = thread();
    let cast = |by: &SigningKey, up, ts| send(&p, &s, DeltaPayload::Vote(vote(by, &reply, up, ts)));
    let result = |a: &Shard, b: &Shard| {
        let votes = exchange(&p, a, b).votes.into_values();
        votes.map(|v| (v.ts, v.approve)).collect::<Vec<_>>()
    };
    let (b, c) = (bob(), carol());
    assert_eq!(
        result(&cast(&b, true, 1), &cast(&b, false, 2)),
        [(2, false)]
    );
    assert_eq!(result(&cast(&b, false, 1), &cast(&b, true, 2)), [(2, true)]);
    assert_eq!(result(&cast(&b, true, 1), &cast(&b, false, 1)), [(1, true)]);
    assert_eq!(result(&cast(&b, true, 1), &cast(&c, false, 1)).len(), 2);
}

#[test]
fn a_quote_needs_the_post_that_it_quotes() {
    let (p, s, _) = thread();
    let elsewhere = post(&carol(), "not here", 5);
    let q = DeltaPayload::QuoteAttestation(quote(&bob(), 1, &elsewhere, 1));
    assert!(send(&p, &s, q) == s);
}

#[test]
fn a_vote_needs_its_post() {
    let (p, s, _) = thread();
    let unknown = post(&carol(), "not here", 5);
    let v = change(DeltaPayload::Vote(vote(&bob(), &unknown, true, 1)));
    assert!(updated(&p, &s, vec![v.clone()]).unwrap() == s);
    // Both may come together, in any order.
    let both = updated(&p, &s, vec![v, change(DeltaPayload::Post(unknown))]).unwrap();
    assert_eq!((both.replies.len(), both.votes.len()), (2, 1));
}

// ─── Limits ──────────────────────────────────────────────────────────

/// Files replies without sending each one, which would be slow.
fn fill(s: &mut Shard, by: &SigningKey, count: usize, timestamp: i64) {
    for i in 0..count {
        let r = post(by, &format!("filler {i}"), timestamp);
        s.replies.insert(r.post_id(), r);
    }
}

#[test]
fn a_full_thread_keeps_its_oldest_replies() {
    let (p, mut s, _) = thread();
    for i in 0..4 {
        fill(&mut s, &key(20 + i), MAX_REPLIES_PER_AUTHOR, 200);
    }
    let room = MAX_POSTS - 2 - s.replies.len();
    fill(&mut s, &key(24), room, 200);
    let last = |by: &SigningKey, ts| {
        let full = send(&p, &s, DeltaPayload::Post(post(by, "last", ts)));
        assert_eq!(full.replies.len(), MAX_POSTS - 1);
        full
    };
    let (early, late) = (last(&carol(), 300), last(&bob(), 301));
    assert!(exchange(&p, &early, &late) == early);
    // Votes still fit.
    let reply = early.replies.values().next().unwrap();
    let v = DeltaPayload::Vote(vote(&carol(), reply, true, 1));
    assert_eq!(send(&p, &early, v).votes.len(), 1);
    // A new box may not hold more.
    let mut over = early.clone();
    over.replies.extend(late.replies);
    assert!(!accepts(&p, &over));
}

#[test]
fn a_member_adds_only_so_many_replies() {
    let (p, mut s, _) = thread();
    fill(&mut s, &carol(), MAX_REPLIES_PER_AUTHOR - 1, 200);
    let last = |ts| send(&p, &s, DeltaPayload::Post(post(&carol(), "last", ts)));
    let (early, late) = (last(300), last(301));
    assert_eq!(early.replies.len(), MAX_REPLIES_PER_AUTHOR + 1);
    assert!(exchange(&p, &early, &late) == early);
}

/// Someone with one key sends as many replies as fit, all with a false old date.
#[test]
fn one_member_cannot_wipe_a_thread() {
    let (p, s, _) = thread();
    let mut flood = s.clone();
    fill(&mut flood, &key(67), MAX_POSTS - 2, 1);
    let mut busy = s.clone();
    for i in 0..3 {
        fill(&mut busy, &key(20 + i), MAX_REPLIES_PER_AUTHOR, 200);
    }
    let after = merge(&p, &busy, &flood);
    assert!(busy.replies.keys().all(|id| after.replies.contains_key(id)));
    assert_eq!(
        after.replies.len(),
        busy.replies.len() + MAX_REPLIES_PER_AUTHOR
    );
}

#[test]
fn a_member_adds_only_so_many_quotes() {
    let (p, mut s, reply) = thread();
    for i in 0..MAX_QUOTES_PER_AUTHOR - 1 {
        let q = quote(&bob(), i as u8, &reply, 200);
        s.quotes
            .insert((q.target_post_id, q.source_post_id, q.author), q);
    }
    let last = |by: &SigningKey, source, ts| {
        let q = quote(by, source, &reply, ts);
        send(&p, &s, DeltaPayload::QuoteAttestation(q))
    };
    let (early, late) = (last(&bob(), 101, 300), last(&bob(), 100, 301));
    assert_eq!(early.quotes.len(), MAX_QUOTES_PER_AUTHOR);
    assert!(exchange(&p, &early, &late) == early);
    // Others are not affected.
    let both = exchange(&p, &early, &last(&carol(), 100, 400));
    assert_eq!(both.quotes.len(), MAX_QUOTES_PER_AUTHOR + 1);
}

/// Bob is at his limit of quotes and signed one of them twice. Three copies must not go
/// round in a circle.
#[test]
fn copies_settle_when_a_quote_was_signed_twice() {
    let (p, s, reply) = thread();
    let with = |s: &Shard, q| send(&p, s, DeltaPayload::QuoteAttestation(q));
    let few =
        (0..MAX_QUOTES_PER_AUTHOR as u8 - 1).fold(s, |s, i| with(&s, quote(&bob(), i, &reply, 10)));
    let twice = |thread, ts| {
        let mut q = quote(&bob(), 100, &reply, ts);
        q.source_thread_id = [thread; 32];
        q.signature = bob().sign(&q.signing_bytes());
        q
    };
    let copies = [quote(&bob(), 99, &reply, 10), twice(2, 1), twice(1, 100)];
    let copies = copies.map(|q| with(&few, q));
    save(&p, &copies.each_ref());
    settled(&p, copies[0].clone(), &copies);
}

/// Receives all the copies. After that, none of them may change anything.
fn settled(p: &ThreadShardParams, s: Shard, copies: &[Shard]) -> Shard {
    let end = copies.iter().fold(s, |s, x| merge(p, &s, x));
    for x in copies {
        assert!(merge(p, &end, x) == end, "an old copy changes it again");
    }
    end
}

// ─── Everything at once ──────────────────────────────────────────────

/// Three copies that each saw a random part of the same events. However they are grouped,
/// they end up the same after one more exchange, and then stay that way.
fn copies_agree_however_they_meet(seed: u64) {
    let (p, base, reply) = thread();
    let members = [alice(), bob(), carol()];
    let posts: Vec<_> = (0..6)
        .map(|i| post(&members[i % 3], &format!("post {i}"), 200 + i as i64))
        .collect();
    let mut events: Vec<_> = posts.iter().cloned().map(DeltaPayload::Post).collect();
    for (i, by) in members.iter().enumerate() {
        for (j, target) in posts.iter().enumerate().skip(i) {
            let v = vote(by, target, j % 2 == 0, (i + j) as i64 % 3);
            events.push(DeltaPayload::Vote(v));
            let q = quote(by, j as u8, target, 1);
            events.push(DeltaPayload::QuoteAttestation(q));
        }
        events.push(DeltaPayload::Vote(vote(by, &reply, i == 0, 1)));
        events.push(DeltaPayload::Vote(vote(by, &reply, i != 0, 1)));
    }
    for ts in [1, 2] {
        let b = ban(&admin(), &members[ts as usize], ts, "spam");
        events.push(DeltaPayload::Ban(b));
        events.push(DeltaPayload::Tombstone(hide(&admin(), &reply, ts, "x")));
        let kept = [&reply, &posts[ts as usize], &posts[3]];
        let c = close(&admin(), &p.thread_id, ts, &kept);
        events.push(DeltaPayload::CloseThread(c));
    }

    let mut random = 0x9E37_79B9_7F4A_7C15 ^ seed;
    let mut one_in = |n: u64| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        random % n == 0
    };
    for _ in 0..20 {
        let mut copy_of_some = || {
            let seen = events.iter().fold(base.clone(), |s, x| {
                let rare = matches!(x, DeltaPayload::Ban(_) | DeltaPayload::CloseThread(_));
                match one_in(if rare { 6 } else { 2 }) {
                    true => slip_in(&s, x.clone()),
                    false => s,
                }
            });
            merge(&p, &base, &seen)
        };
        let copies = [copy_of_some(), copy_of_some(), copy_of_some()];
        let [a, b, c] = &copies;
        save(&p, &[a, b, c]);
        let left = merge(&p, &merge(&p, a, b), c);
        let right = merge(&p, a, &merge(&p, b, c));
        settled(&p, exchange(&p, &left, &right), &copies);
    }
}

#[test]
fn copies_agree_however_they_meet_1() {
    copies_agree_however_they_meet(1);
}
#[test]
fn copies_agree_however_they_meet_2() {
    copies_agree_however_they_meet(2);
}
#[test]
fn copies_agree_however_they_meet_3() {
    copies_agree_however_they_meet(3);
}

// ─── What copies compare ─────────────────────────────────────────────

#[test]
fn a_copy_is_sent_only_when_the_other_differs() {
    let (p, s, reply) = thread();
    let state = |s: &Shard| State::from(cbor(s));
    let settings = || Parameters::from(cbor(&p));
    let summary = |s| ThreadShard::summarize_state(settings(), state(s)).unwrap();
    let sent = |s, to: StateSummary<'static>| {
        let delta = ThreadShard::get_state_delta(settings(), state(s), to).unwrap();
        delta.as_ref().to_vec()
    };
    let hidden = |why| {
        let t = hide(&admin(), &reply, 1, why);
        send(&p, &s, DeltaPayload::Tombstone(t))
    };
    let (a, b) = (hidden("spam"), hidden("worse"));
    assert!(sent(&a, summary(&a)).is_empty());
    assert_eq!(sent(&a, summary(&b)), cbor(&a));
    assert_eq!(sent(&a, summary(&s)), cbor(&a));
    let empty = ThreadShard::summarize_state(settings(), State::from(vec![])).unwrap();
    assert_eq!(sent(&s, empty), cbor(&s));
}

#[test]
fn an_empty_box_is_fine() {
    let (p, s, _) = thread();
    let valid = ThreadShard::validate_state(
        Parameters::from(cbor(&p)),
        State::from(vec![]),
        RelatedContracts::default(),
    );
    assert!(matches!(valid, Ok(ValidateResult::Valid)));
    let nothing = UpdateData::State(State::from(vec![]));
    assert!(updated(&p, &s, vec![nothing]).unwrap() == s);
}

#[test]
fn a_change_in_another_format_is_refused() {
    let (p, s, reply) = thread();
    let good = DeltaEnvelope {
        payload: DeltaPayload::Vote(vote(&carol(), &reply, true, 1)),
    }
    .encode();
    assert_eq!(good[..2], [ENVELOPE_VERSION, 9]);
    for (at, value) in [(0, ENVELOPE_VERSION + 1), (1, 1)] {
        let mut bad = good.clone();
        bad[at] = value;
        assert!(updated(&p, &s, vec![UpdateData::Delta(bad.into())]).is_err());
    }
    let short = UpdateData::Delta(vec![ENVELOPE_VERSION].into());
    assert!(updated(&p, &s, vec![short]).is_err());
}

// ─── Names ───────────────────────────────────────────────────────────

#[test]
fn votes_and_named_posts_need_a_claimed_name() {
    let (p, s, reply) = thread();
    let named = |by: &SigningKey, name: &str| {
        let name = Some(name.to_string());
        DeltaPayload::Post(post_with(by, |b| b.author_name = name))
    };
    let v = DeltaPayload::Vote(vote(&bob(), &reply, true, 1));
    let bobs = named(&bob(), "bob");
    let with = |names: &NameRegistryMirror, x: &DeltaPayload| {
        let data = vec![change(x.clone()), names_from(NAMES, names)];
        update(&p, &s, data)
    };
    let mut nobody = names();
    nobody.claims.remove(&id_of(&bob()));
    let mut forged = names();
    forged.claims.get_mut(&id_of(&bob())).unwrap().name = "bob2".into();
    let mut swapped = names();
    let carols = swapped.claims[&id_of(&carol())].clone();
    swapped.claims.insert(id_of(&bob()), carols);

    for x in [&v, &bobs] {
        assert!(with(&names(), x).is_ok());
        assert!(with(&nobody, x).is_err());
        assert!(with(&forged, x).is_err());
        assert!(with(&swapped, x).is_err());
        // Without the names, the contract asks for them, for a change and for a copy.
        for data in [change(x.clone()), copy(&slip_in(&s, x.clone()))] {
            let asked = update(&p, &s, vec![data]).unwrap();
            assert!(asked.new_state.is_none());
            assert_eq!(asked.related.len(), 1);
            let address = asked.related[0].contract_instance_id;
            assert_eq!(address.as_bytes(), NAMES);
        }
    }
    assert!(with(&names(), &named(&bob(), "carol")).is_err());
    let plain = change(DeltaPayload::Post(post(&bob(), "no name", 1)));
    assert!(update(&p, &s, vec![plain.clone()])
        .unwrap()
        .new_state
        .is_some());

    // Names from any other box are not believed.
    let other = names_from([0xC2; 32], &names());
    assert!(update(&p, &s, vec![plain, other]).is_err());

    // A thread that knows no names contract takes no votes.
    let without = ThreadShardParams {
        name_registry: None,
        ..p.clone()
    };
    assert!(update(&without, &s, vec![change(v)]).is_err());
    assert!(update(&without, &s, vec![change(bobs)]).is_ok());
}

/// The admin can remove a name. That must not keep a copy with older posts out.
#[test]
fn what_a_copy_already_holds_needs_no_name() {
    let (p, s, reply) = thread();
    let name = Some("bob".to_string());
    let named = post_with(&bob(), |b| b.author_name = name);
    let s = send(&p, &s, DeltaPayload::Post(named));
    let ours = send(&p, &s, DeltaPayload::Vote(vote(&bob(), &reply, true, 1)));
    let theirs = send(&p, &ours, DeltaPayload::Post(post(&carol(), "new", 9)));
    let mut removed = names();
    removed.claims.remove(&id_of(&bob()));
    let data = vec![copy(&theirs), names_from(NAMES, &removed)];
    let new = update(&p, &ours, data).unwrap().unwrap_valid();
    assert_eq!(new.as_ref(), cbor(&theirs));
}
