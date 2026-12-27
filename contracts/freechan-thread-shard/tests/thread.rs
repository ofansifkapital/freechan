//! Tests of the thread contract.

use ed25519_dalek::Signer;
use freechan_client::Member;
use freechan_common::{v2::*, Id};
use freechan_thread_shard::*;
use freechan_tools::{approve, ban, ban_issuer, certify, close, hide, testing::*, vote};
use freenet_stdlib::prelude::*;
use DeltaPayload::{Ban, CloseThread, Post, Tombstone, Vote};

type Shard = ThreadShardState;
type Thread = TestBox<ThreadShardParams>;

// ─── Making records ──────────────────────────────────────────────────

fn id(byte: u8) -> Id {
    Id::new([byte; 32])
}

fn alice() -> Member {
    member(10)
}
fn bob() -> Member {
    member(11)
}
fn carol() -> Member {
    member(12)
}

fn op() -> PostV2 {
    first_post(&alice(), "first", 100, &["tag"])
}

/// A reply in the thread that `thread()` makes.
fn post(by: &Member, text: &str, timestamp: i64) -> PostV2 {
    reply(by, op().post_id(), text, timestamp)
}

fn vote_on(by: &Member, post: &PostV2, approve: bool, ts: i64) -> DeltaPayload {
    Vote(vote(by, VoteTarget::Post(post.post_id()), approve, ts))
}

/// A reply in another thread that quotes these posts.
fn quote_all(by: &Member, source: &str, targets: &[&PostV2], timestamp: i64) -> Note {
    let post_ref = |target: &&PostV2| PostRef {
        post_id: target.post_id(),
        thread_id: op().post_id(),
    };
    let body = SigningBodyV2 {
        thread_id: Some(id(7)),
        post_refs: targets.iter().map(post_ref).collect(),
        ..text(source, timestamp)
    };
    by.write(body).note()
}

fn quote(by: &Member, source: &str, target: &PostV2, timestamp: i64) -> DeltaPayload {
    DeltaPayload::Note(quote_all(by, source, &[target], timestamp))
}

fn banned(member: &Member, timestamp: i64) -> DeltaPayload {
    Ban(ban(&admin(), member.id(), timestamp, "spam"))
}

fn closed(p: &Thread, timestamp: i64, kept: &[&PostV2]) -> DeltaPayload {
    let kept: Vec<_> = kept.iter().map(|p| p.post_id()).collect();
    CloseThread(close(&admin(), &p.0.thread_id, timestamp, &kept))
}

// ─── Using the contract ──────────────────────────────────────────────

fn settings(op: &PostV2) -> Thread {
    TestBox(ThreadShardParams {
        admin_pubkey: freechan_tools::public(&admin()),
        thread_id: op.post_id(),
        board_tag: "test".into(),
    })
}

/// A thread by Alice with one reply by Bob.
fn thread() -> (Thread, Shard, PostV2) {
    let p = settings(&op());
    let reply = post(&bob(), "reply", 101);
    let s = p.send_all(&Shard::default(), [Post(op()), Post(reply.clone())]);
    assert_eq!((s.op.is_some(), s.replies.len()), (true, 1));
    (p, s, reply)
}

// ─── Forgeries ───────────────────────────────────────────────────────

#[test]
fn honest_records_are_accepted() {
    let (p, s, reply) = thread();
    let long = "x".repeat(256);
    for payload in [
        Post(post(&carol(), &"x".repeat(MAX_POST_TEXT), 1)),
        quote(&carol(), "yes", &reply, 1),
        vote_on(&carol(), &reply, true, 1),
        Tombstone(hide(&admin(), reply.post_id(), 1, &long)),
        Ban(ban(&admin(), carol().id(), 1, &long)),
        closed(&p, 1, &[&reply]),
    ] {
        let sent = p.send(&s, payload.clone());
        assert!(sent != s, "{payload:?}");
        assert!(sent == slip_in(&s, payload.clone()), "{payload:?}");
        assert!(sent == p.merge(&s, &sent), "{payload:?}");
        assert!(sent == p.send(&sent, payload), "sending twice changes it");
    }
}

#[test]
fn forged_records_are_refused() {
    let (p, s, reply) = thread();
    let (thread, bob) = (p.0.thread_id, bob());
    let vote = |by: &Member| vote(by, VoteTarget::Post(reply.post_id()), true, 1);

    // Changed after signing.
    let mut x = post(&bob, "honest", 1);
    x.body.content = "changed".into();
    p.refuses(&s, "post", Post(x));
    let mut x = post(&bob, &"x".repeat(300), 1);
    x.body.content.push('y');
    p.refuses(&s, "end of a long post", Post(x));
    let mut x = vote(&bob);
    x.approve = false;
    p.refuses(&s, "vote", Vote(x));
    let mut x = quote_all(&bob, "honest", &[&reply], 1);
    x.head.start = "changed".into();
    p.refuses(&s, "quote", DeltaPayload::Note(x));

    // Without a genuine credential.
    for (why, by) in cheats() {
        p.refuses(&s, why, Post(post(&by, "never paid", 1)));
        p.refuses(&s, why, Vote(vote(&by)));
        p.refuses(&s, why, quote(&by, "never paid", &reply, 1));
        let op = first_post(&by, "never paid", 1, &["tag"]);
        settings(&op).refuses(&Shard::default(), why, Post(op));
    }

    // Not signed by the admin, or not for this thread.
    let x = hide(&bob.key, reply.post_id(), 1, "spam");
    p.refuses(&s, "hidden by a member", Tombstone(x));
    let x = ban(&bob.key, alice().id(), 1, "spam");
    p.refuses(&s, "banned by a member", Ban(x));
    let x = close(&bob.key, &thread, 1, &[]);
    p.refuses(&s, "closed by a member", CloseThread(x));
    let x = close(&admin(), &id(7), 1, &[]);
    p.refuses(&s, "closes another", CloseThread(x));
    let mut x = close(&admin(), &thread, 1, &[reply.post_id()]);
    x.kept.clear();
    p.refuses(&s, "changed closing", CloseThread(x));

    // From another thread, where it is honest.
    let x = freechan_tools::testing::reply(&bob, id(7), "text", 1);
    p.refuses(&s, "reply from elsewhere", Post(x));
    let x = SigningBodyV2 {
        thread_id: Some(thread),
        title: Some("title".into()),
        ..text("text", 1)
    };
    p.refuses(&s, "reply with a title", Post(bob.write(x)));

    // Signed for another purpose.
    let mut x = post(&bob, "honest", 1);
    x.signature = bob.sign(VOTE_NAMESPACE, &x.body.signing_bytes());
    p.refuses(&s, "a post signed as a vote", Post(x));
    let mut x = post(&bob, "honest", 1);
    x.signature = bob.key.sign(&x.body.signing_bytes()).to_bytes().into();
    p.refuses(&s, "bare bytes", Post(x));
    let mut x = ban(&admin(), carol().id(), 1, "spam");
    x.signature = hide(&admin(), carol().id(), 1, "spam").signature;
    p.refuses(&s, "a ban signed as something else", Ban(x));

    // Another issuer, whom the admin approved too.
    let mut x = post(&bob, "honest", 1);
    let other = member_of(&key(77), 11);
    (x.body.issuer, x.credential) = (other.issuer, other.credential);
    p.refuses(&s, "moved to another issuer", Post(x));

    // Over a limit, or not for a thread at all.
    let x = post(&bob, &"x".repeat(MAX_POST_TEXT + 1), 1);
    p.refuses(&s, "too long", Post(x));
    p.refuses(&s, "empty", Post(post(&bob, "", 1)));
    let long = "x".repeat(257);
    let x = hide(&admin(), reply.post_id(), 1, &long);
    p.refuses(&s, "long reason", Tombstone(x));
    let x = ban(&admin(), bob.id(), 1, &long);
    p.refuses(&s, "long reason", Ban(x));
    let mut x = vote(&bob);
    x.target = VoteTarget::Author(reply.post_id());
    x.signature = bob.sign(VOTE_NAMESPACE, &x.signing_bytes());
    p.refuses(&s, "vote on a member", Vote(x));
}

#[test]
fn a_box_takes_only_its_own_first_post() {
    let (p, s, _) = thread();
    let other = first_post(&alice(), "another thread", 1, &["tag"]);
    p.refuses_copy(
        &s,
        "a second one",
        &Shard {
            op: Some(other.clone()),
            ..s.clone()
        },
    );
    p.refuses(&Shard::default(), "in an empty box", Post(other));
}

/// Each record is honest, but filed as if it were about something else.
#[test]
fn records_filed_in_the_wrong_place_are_refused() {
    let (p, s, reply) = thread();
    let (r, b, c) = (reply.post_id(), bob().id(), carol().id());
    let here = p.0.thread_id;
    let v = vote(&bob(), VoteTarget::Post(r), true, 1);
    type Cheat<'a> = (&'a str, &'a dyn Fn(&mut Shard));
    let cheats: [Cheat; 10] = [
        ("reply", &|s| drop(s.replies.insert(id(9), reply.clone()))),
        ("first post as a reply", &|s| {
            s.replies.insert(here, s.op.clone().unwrap());
        }),
        ("reply as the first post", &|s| s.op = Some(reply.clone())),
        ("voter", &|s| s.votes.extend([((c, r), v.clone())])),
        ("vote", &|s| s.votes.extend([((b, here), v.clone())])),
        ("quoting post", &|s| {
            let note = quote_all(&bob(), "yes", &[&reply], 1);
            s.quotes.insert(id(1), note);
        }),
        ("quoting post of this thread", &|s| {
            let mut body = post(&bob(), "x", 1).body;
            body.post_refs = quote_all(&bob(), "x", &[&reply], 1).head.post_refs;
            let note = bob().write(body).note();
            s.quotes.insert(note.post_id(), note);
        }),
        ("ban", &|s| {
            let ban = ban(&admin(), member(66).id(), 1, "spam");
            s.moderation.bans.insert(c, ban);
        }),
        ("hidden post", &|s| {
            let t = hide(&admin(), id(9), 1, "spam");
            s.moderation.hidden.insert(r, t);
        }),
        ("closing", &|s| {
            s.closed = Some(close(&admin(), &id(7), 1, &[]))
        }),
    ];
    for (what, cheat) in cheats {
        let mut bad = s.clone();
        cheat(&mut bad);
        p.refuses_copy(&s, what, &bad);
    }
}

#[test]
fn a_new_box_with_anything_that_is_not_allowed_is_refused() {
    let (p, s, reply) = thread();
    assert!(!p.accepts(&slip_in(&s, banned(&bob(), 1))));
    assert!(!p.accepts(&slip_in(&s, closed(&p, 1, &[]))));
    let mut stray = slip_in(&s, vote_on(&bob(), &reply, true, 1));
    assert!(p.accepts(&stray));
    stray.replies.clear();
    assert!(!p.accepts(&stray));
}

// ─── Bans and hidden posts ───────────────────────────────────────────

#[test]
fn a_ban_removes_all_that_the_member_did_and_nothing_else() {
    let (p, s, reply) = thread();
    let kept = post(&carol(), "stays", 102);
    let before = [
        Post(kept.clone()),
        vote_on(&bob(), &kept, true, 1),
        vote_on(&carol(), &reply, true, 1),
        vote_on(&carol(), &op(), true, 1),
        quote(&bob(), "one", &kept, 1),
        quote(&carol(), "two", &kept, 1),
    ];
    let s = p.send_all(&s, before);
    assert_eq!((s.votes.len(), s.quotes.len()), (3, 2));

    let s = p.send(&s, banned(&bob(), 9));
    assert_eq!(s.op, Some(op()));
    assert_eq!(s.replies.values().collect::<Vec<_>>(), [&kept]);
    let votes: Vec<_> = s.votes.keys().copied().collect();
    assert_eq!(votes, [(carol().id(), op().post_id())]);
    let quoting: Vec<_> = s.quotes.values().map(|q| q.head.author).collect();
    assert_eq!(quoting, [carol().id()]);

    // Nothing gets in afterwards, whatever its date.
    for late in [
        Post(post(&bob(), "false date", 1)),
        vote_on(&bob(), &kept, true, 1),
        quote(&bob(), "three", &kept, 1),
    ] {
        assert!(p.send(&s, late) == s);
    }
}

#[test]
fn the_first_post_of_a_banned_member_stays() {
    let (p, s, reply) = thread();
    let after = p.send(&s, banned(&alice(), 9));
    assert_eq!(after.op, s.op);
    assert!(after.replies.contains_key(&reply.post_id()));
    // Also when the ban arrives first.
    let early = p.send(&Shard::default(), banned(&alice(), 9));
    assert!(p.exchange(&early, &s) == after);
}

#[test]
fn a_copy_with_a_ban_still_receives_newer_posts() {
    let (p, s, _) = thread();
    let ours = p.send(&s, banned(&bob(), 9));
    let newer = post(&carol(), "newer", 103);
    let missed = Post(post(&bob(), "missed", 102));
    let theirs = p.send_all(&s, [missed, Post(newer.clone())]);
    let both = p.exchange(&ours, &theirs);
    assert_eq!(both.replies.into_values().collect::<Vec<_>>(), [newer]);
}

#[test]
fn a_hidden_reply_stays_but_a_hidden_quote_goes() {
    let (p, s, reply) = thread();
    let note = quote_all(&carol(), "bad", &[&reply], 1);
    let s = p.send(&s, DeltaPayload::Note(note.clone()));
    let hidden = |post| Tombstone(hide(&admin(), post, 1, "spam"));
    let s = p.send_all(&s, [hidden(note.post_id()), hidden(reply.post_id())]);
    assert_eq!((s.replies.len(), s.quotes.len()), (1, 0));
    assert!(p.send(&s, DeltaPayload::Note(note)) == s);
}

// ─── Closing ─────────────────────────────────────────────────────────

#[test]
fn a_closed_thread_keeps_what_the_admin_kept() {
    let (p, s, reply) = thread();
    let ours = p.send(&s, closed(&p, 1, &[&reply]));
    let late = post(&carol(), "late", 50);
    assert!(p.send(&ours, Post(late.clone())) == ours);

    // A copy that missed the closing is not refused, and what else it has arrives.
    let theirs = p.send_all(&s, [Post(late), banned(&member(66), 1)]);
    let both = p.exchange(&ours, &theirs);
    assert!(both.closed.is_some() && both.moderation.bans.len() == 1);
    assert_eq!(both.replies, s.replies);

    // Votes go on.
    let v = vote_on(&carol(), &reply, true, 1);
    assert_eq!(p.send(&both, v).votes.len(), 1);

    // The admin may correct the list, and an old copy does not undo it.
    let mut last = both;
    for (ts, kept) in [(2, &[][..]), (3, &[&reply])] {
        let corrected = p.send(&last, closed(&p, ts, kept));
        assert_eq!(corrected.closed.as_ref().unwrap().kept.len(), kept.len());
        assert!(corrected.replies.is_empty());
        assert!(p.exchange(&corrected, &last) == corrected);
        last = corrected;
    }
}

// ─── Two records for the same thing ──────────────────────────────────

#[test]
fn copies_agree_when_the_admin_did_something_twice() {
    let (p, s, reply) = thread();
    let (member, post) = (carol().id(), reply.post_id());
    let banned = |ts, why| p.send(&s, Ban(ban(&admin(), member, ts, why)));
    let hidden = |ts, why| p.send(&s, Tombstone(hide(&admin(), post, ts, why)));
    for (first, second) in [("b", "a"), ("a", "b")] {
        let both = p.exchange(&banned(1, first), &banned(2, second));
        assert_eq!(both.moderation.bans[&member].timestamp, 2);
        let both = p.exchange(&hidden(1, first), &hidden(2, second));
        assert_eq!(both.moderation.hidden[&post].timestamp, 2);
    }
    p.exchange(&banned(1, "a"), &banned(1, "b"));
    p.exchange(&hidden(1, "a"), &hidden(1, "b"));
}

/// The issuer may have stamped one member twice.
#[test]
fn copies_agree_when_a_member_has_two_credentials() {
    let (p, s, reply) = thread();
    let again = admitted_again(&bob());
    let op = |by: &Member| first_post(by, "by bob", 1, &["tag"]);
    let own = settings(&op(&bob()));
    let [a, b] = [bob(), again.clone()].map(|by| own.send(&Shard::default(), Post(op(&by))));
    own.exchange(&a, &b);
    for make in [
        |by: &Member, _: &PostV2| Post(post(by, "reply", 101)),
        |by: &Member, reply: &PostV2| vote_on(by, reply, true, 1),
        |by: &Member, reply: &PostV2| quote(by, "yes", reply, 1),
    ] {
        let [a, b] = [bob(), again.clone()].map(|by| slip_in(&s, make(&by, &reply)));
        p.exchange(&a, &b);
    }
    // One copy may hold both.
    let both = [
        vote_on(&again, &reply, true, 1),
        Post(post(&bob(), "new", 1)),
    ];
    p.send_all(&s, both);
}

#[test]
fn the_newest_vote_of_each_member_counts() {
    let (p, s, reply) = thread();
    let cast = |by: &Member, up, ts| p.send(&s, vote_on(by, &reply, up, ts));
    let result = |a: &Shard, b: &Shard| {
        let votes = p.exchange(a, b).votes.into_values();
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

/// The member has two issuers, and one of them is banned later.
#[test]
fn a_vote_through_a_banned_issuer_never_replaces_another() {
    let (p, s, reply) = thread();
    let stolen = key(77);
    let vote = |by: &Member, ts| vote_on(by, &reply, true, ts);
    let honest = slip_in(&s, vote(&bob(), 1));
    let newer = slip_in(&s, vote(&member_of(&stolen, 11), 2));
    let ban = ban_issuer(&admin(), freechan_tools::public(&stolen), &[], 1, "stolen");
    let banned = p.send(&s, Ban(ban));
    let both = p.exchange(&honest, &banned);
    assert_eq!(both.votes.len(), 1);
    assert!(p.exchange(&both, &newer) == both);
    p.settled(both, &[honest, newer, banned]);
}

/// Two copies of a post that differ only in the certificate have the same ID, and one replaces the
/// other. So only the author may choose it.
#[test]
fn a_thief_of_an_issuer_key_cannot_change_a_post_of_an_honest_member() {
    let (p, s, _) = thread();
    let certificate = |day: i64, nonce| certify(&issuer(), &bob().id(), 86400 * day, id(nonce));
    let mut by = bob();
    by.credential.certificate = certificate(20_000, 7).unwrap();
    let honest = post(&by, "honest", 1);
    let s = p.send(&s, Post(honest.clone()));
    let mut changed = honest;
    // Of two equal posts, the one with the smaller bytes stays.
    changed.credential.certificate = certificate(30_000, 0).unwrap();
    p.refuses(&s, "another certificate", Post(changed));
}

#[test]
fn nobody_can_put_another_approval_on_a_post() {
    let (p, s, _) = thread();
    // The admin approved the same issuer twice.
    let approval = |day: i64| approve(&admin(), bob().issuer, 86400 * day).approval;
    let mut by = bob();
    by.credential.approval = approval(20_000);
    let honest = post(&by, "honest", 1);
    let s = p.send(&s, Post(honest.clone()));
    let mut changed = honest;
    // Of two equal posts, the one with the smaller bytes stays.
    changed.credential.approval = approval(10_000);
    p.refuses(&s, "another approval", Post(changed));
}

#[test]
fn a_day_that_starts_at_noon_is_refused_though_it_is_signed() {
    let (p, s, _) = thread();
    let noon = 86400 / 2;
    let mut by = bob();
    by.credential.certificate = certify(&issuer(), &by.id(), noon, Id::default()).unwrap();
    p.refuses(&s, "certificate", Post(post(&by, "x", 1)));
    let mut by = bob();
    by.credential.approval = approve(&admin(), by.issuer, noon).approval;
    p.refuses(&s, "approval", Post(post(&by, "x", 1)));
}

#[test]
fn a_certificate_of_one_issuer_is_not_remembered_for_another() {
    let (p, s, _) = thread();
    let mut moved = member_of(&key(77), 11);
    moved.credential.certificate = bob().credential.certificate;
    p.refuses(&s, "alone", Post(post(&moved, "x", 1)));
    // The box sees sometimes the one first, and sometimes the other.
    for text in ["a", "b", "c", "d", "e", "f"] {
        let mut both = s.clone();
        for post in [post(&bob(), text, 1), post(&moved, text, 1)] {
            both.replies.insert(post.post_id(), post);
        }
        p.refuses_copy(&s, "together", &both);
    }
}

#[test]
fn a_banned_issuer_takes_replies_quotes_and_votes_along() {
    let (p, mut s, reply) = thread();
    let stolen = key(77);
    let [kept, thief] = [12, 13].map(|seed| member_of(&stolen, seed));
    for by in [&kept, &thief] {
        let quote = quote(by, "yes", &reply, 1);
        s = p.send_all(
            &s,
            [Post(post(by, "x", 1)), quote, vote_on(by, &reply, true, 1)],
        );
    }
    let count = |s: &Shard| [s.replies.len(), s.quotes.len(), s.votes.len()];
    assert_eq!(count(&s), [3, 2, 2]);
    let ban_all = ban_issuer(
        &admin(),
        freechan_tools::public(&stolen),
        &[kept.id()],
        1,
        "x",
    );
    let after = p.send(&s, Ban(ban_all));
    assert_eq!(count(&after), [2, 1, 1]);
    // A copy that still holds one of them is not settled.
    let mut copies = [after.clone(), after.clone(), after.clone()];
    copies[0].replies = s.replies.clone();
    copies[1].quotes = s.quotes.clone();
    copies[2].votes = s.votes.clone();
    for copy in copies {
        assert!(!p.accepts(&copy));
    }
    // Kept, but also banned alone.
    assert_eq!(count(&p.send(&after, banned(&kept, 1))), [1, 0, 0]);
}

#[test]
fn a_quote_needs_a_post_that_it_quotes() {
    let (p, s, reply) = thread();
    let unknown = post(&carol(), "not here", 5);
    assert!(p.send(&s, quote(&bob(), "yes", &unknown, 1)) == s);
    // One is enough.
    let two = quote_all(&bob(), "yes", &[&unknown, &reply], 1);
    assert_eq!(p.send(&s, DeltaPayload::Note(two)).quotes.len(), 1);
}

#[test]
fn a_vote_needs_its_post() {
    let (p, s, _) = thread();
    let unknown = post(&carol(), "not here", 5);
    let v = vote_on(&bob(), &unknown, true, 1);
    assert!(p.send(&s, v.clone()) == s);
    // Both may come together, in any order.
    let both = [v, Post(unknown)].map(|payload| DeltaEnvelope { payload }.encode());
    let both = p.receive(&s, &[&both[0], &both[1]]).unwrap();
    assert_eq!((both.replies.len(), both.votes.len()), (2, 1));
}

// ─── Limits ──────────────────────────────────────────────────────────

/// Files replies without sending each one, which would be slow.
fn fill(s: &mut Shard, by: &Member, count: usize, timestamp: i64) {
    for i in 0..count {
        let r = post(by, &format!("filler {i}"), timestamp);
        s.replies.insert(r.post_id(), r);
    }
}

#[test]
fn a_full_thread_keeps_its_oldest_replies() {
    let (p, mut s, _) = thread();
    for i in 0..4 {
        fill(&mut s, &member(20 + i), MAX_REPLIES_PER_AUTHOR, 200);
    }
    let room = MAX_POSTS - 2 - s.replies.len();
    fill(&mut s, &member(24), room, 200);
    let last = |by: &Member, ts| {
        let full = p.send(&s, Post(post(by, "last", ts)));
        assert_eq!(full.replies.len(), MAX_POSTS - 1);
        full
    };
    let (early, late) = (last(&carol(), 300), last(&bob(), 301));
    assert!(p.exchange(&early, &late) == early);
    // Votes still fit.
    let reply = early.replies.values().next().unwrap();
    let v = vote_on(&carol(), reply, true, 1);
    assert_eq!(p.send(&early, v).votes.len(), 1);
    // A new box may not hold more.
    let mut over = early.clone();
    over.replies.extend(late.replies);
    assert!(!p.accepts(&over));
}

#[test]
fn a_member_adds_only_so_many_replies() {
    let (p, mut s, _) = thread();
    fill(&mut s, &carol(), MAX_REPLIES_PER_AUTHOR - 1, 200);
    let last = |ts| p.send(&s, Post(post(&carol(), "last", ts)));
    let (early, late) = (last(300), last(301));
    assert_eq!(early.replies.len(), MAX_REPLIES_PER_AUTHOR + 1);
    assert!(p.exchange(&early, &late) == early);
}

/// Someone with one key sends as many replies as fit, all with a false old date.
#[test]
fn one_member_cannot_wipe_a_thread() {
    let (p, s, _) = thread();
    let mut flood = s.clone();
    fill(&mut flood, &member(67), MAX_POSTS - 2, 1);
    let mut busy = s.clone();
    for i in 0..3 {
        fill(&mut busy, &member(20 + i), MAX_REPLIES_PER_AUTHOR, 200);
    }
    let after = p.merge(&busy, &flood);
    assert!(busy.replies.keys().all(|id| after.replies.contains_key(id)));
    assert_eq!(
        after.replies.len(),
        busy.replies.len() + MAX_REPLIES_PER_AUTHOR
    );
}

#[test]
fn a_member_adds_only_so_many_quotes() {
    let (p, s, reply) = thread();
    let before = 1..MAX_QUOTES_PER_AUTHOR;
    let before = before.map(|i| quote(&bob(), &format!("quote {i}"), &reply, 200));
    let s = before.fold(s, |s, q| slip_in(&s, q));
    let last = |by: &Member, ts| p.send(&s, quote(by, "last", &reply, ts));
    let (early, late) = (last(&bob(), 300), last(&bob(), 301));
    assert_eq!(early.quotes.len(), MAX_QUOTES_PER_AUTHOR);
    assert!(p.exchange(&early, &late) == early);
    // Others are not affected.
    let both = p.exchange(&early, &last(&carol(), 400));
    assert_eq!(both.quotes.len(), MAX_QUOTES_PER_AUTHOR + 1);
}

// ─── Everything at once ──────────────────────────────────────────────

fn copies_agree_however_they_meet(seed: u64) {
    let (p, base, reply) = thread();
    let stolen = key(77);
    let members = [alice(), bob(), carol(), member_of(&stolen, 11)];
    let posts: Vec<_> = (0..6)
        .map(|i| post(&members[i % 4], &format!("post {i}"), 200 + i as i64))
        .collect();
    let mut events: Vec<_> = posts.iter().cloned().map(Post).collect();
    for (i, by) in members.iter().enumerate() {
        for (j, target) in posts.iter().enumerate().skip(i) {
            events.push(vote_on(by, target, j % 2 == 0, (i + j) as i64 % 3));
            let both = quote_all(by, &format!("quote {j}"), &[target, &posts[0]], 1);
            events.push(DeltaPayload::Note(both));
        }
        events.push(vote_on(by, &reply, i == 0, 1));
        events.push(vote_on(by, &reply, i != 0, 1));
    }
    for ts in [1, 2] {
        events.push(banned(&members[2], ts));
        let keep = [bob().id()];
        let issuer = freechan_tools::public(&stolen);
        let ban = ban_issuer(&admin(), issuer, &keep[..2 - ts as usize], ts, "x");
        events.push(Ban(ban));
        events.push(Tombstone(hide(&admin(), reply.post_id(), ts, "x")));
        let kept = [&reply, &posts[ts as usize], &posts[3]];
        events.push(closed(&p, ts, &kept));
    }
    p.agrees_however_copies_meet(&base, &events, seed);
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

// ─── What Freenet itself calls ───────────────────────────────────────

/// The three contracts share this code, so it is tested only here.
#[test]
fn freenet_reaches_every_step() {
    let (p, s, reply) = thread();
    let settings = || Parameters::from(pack(&p.0));
    let state = |s: &Shard| State::from(pack(s));
    let valid = |bytes: Vec<u8>| {
        ThreadShard::validate_state(settings(), State::from(bytes), RelatedContracts::default())
    };
    assert_eq!(valid(pack(&s)).unwrap(), ValidateResult::Valid);
    assert_eq!(valid(vec![]).unwrap(), ValidateResult::Valid);
    assert!(valid(pack(&slip_in(&s, banned(&bob(), 1)))).is_err());
    let rubbish = [pack(&s), vec![0]].concat();
    assert!(valid(rubbish).is_err());

    let update = |data| ThreadShard::update_state(settings(), state(&s), vec![data]);
    let new = |data| update(data).unwrap().unwrap_valid().as_ref().to_vec();
    let change = |payload| UpdateData::Delta(DeltaEnvelope { payload }.encode().into());
    let v = vote_on(&carol(), &reply, true, 1);
    let voted = p.send(&s, v.clone());
    assert_eq!(new(change(v)), pack(&voted));
    assert_eq!(new(UpdateData::State(state(&voted))), pack(&voted));
    assert_eq!(new(UpdateData::State(State::from(vec![]))), pack(&s));
    let unpaid = post(&cheats()[0].1, "never paid", 1);
    assert!(update(change(Post(unpaid))).is_err());
    assert!(update(UpdateData::RelatedState {
        related_to: ContractInstanceId::new([1; 32]),
        state: state(&s),
    })
    .is_err());

    let summary = |bytes| ThreadShard::summarize_state(settings(), State::from(bytes)).unwrap();
    let sent = |to| ThreadShard::get_state_delta(settings(), state(&s), to).unwrap();
    assert!(sent(summary(pack(&s))).as_ref().is_empty());
    // For a new box, and for a summary that nobody would make.
    for summary in [summary(vec![]), vec![].into(), vec![1; 17].into()] {
        assert_eq!(sent(summary).as_ref(), pack(&s));
    }
}

#[test]
fn a_change_in_another_format_is_refused() {
    let (p, s, reply) = thread();
    let payload = vote_on(&carol(), &reply, true, 1);
    let good = DeltaEnvelope { payload }.encode();
    assert_eq!(good[..2], [ENVELOPE_VERSION, 6]);
    assert!(p.receive(&s, &[&good]).is_ok());
    for (at, value) in [(0, ENVELOPE_VERSION + 1), (1, 1)] {
        let mut bad = good.clone();
        bad[at] = value;
        assert!(p.receive(&s, &[&bad]).is_err());
    }
    assert!(p.receive(&s, &[&[ENVELOPE_VERSION]]).is_err());
}
