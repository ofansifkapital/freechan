//! Tests of the profile contract.

use freechan_client::Member;
use freechan_common::{v2::*, Id};
use freechan_tools::{ban, ban_issuer, hide, testing::*, vote};
use freechan_user_shard::*;
use DeltaPayload::{Ban, Tombstone, Vote};

type Profile = UserShardState;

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

/// Alice's.
fn profile() -> TestBox<UserShardParams> {
    TestBox(UserShardParams {
        admin_pubkey: freechan_tools::public(&admin()),
        board_tag: "test".into(),
        member: alice().id(),
    })
}

fn thread_by(by: &Member, text: &str, timestamp: i64) -> Note {
    first_post(by, text, timestamp, &["craft"]).note()
}

fn reply_by(by: &Member, text: &str, timestamp: i64) -> Note {
    reply(by, id(7), text, timestamp).note()
}

fn note(note: &Note) -> DeltaPayload {
    DeltaPayload::Note(note.clone())
}

fn vote_by(by: &Member, about: &Member, approve: bool, ts: i64) -> DeltaPayload {
    Vote(vote(by, VoteTarget::Author(about.id()), approve, ts))
}

fn banned(member: &Member, timestamp: i64) -> DeltaPayload {
    Ban(ban(&admin(), member.id(), timestamp, "spam"))
}

fn hidden(note: &Note, reason: &str) -> DeltaPayload {
    Tombstone(hide(&admin(), note.post_id(), 1, reason))
}

/// With a thread, a reply, and a vote by Bob.
fn filled() -> (Profile, [Note; 2]) {
    let notes = [
        thread_by(&alice(), "first", 1),
        reply_by(&alice(), "reply", 2),
    ];
    let s = profile().send_all(&Profile::default(), notes.each_ref().map(note));
    let s = profile().send(&s, vote_by(&bob(), &alice(), true, 1));
    assert_eq!((s.notes.len(), s.votes.len()), (2, 1));
    (s, notes)
}

#[test]
fn honest_records_are_accepted() {
    let (p, (s, [thread, _])) = (profile(), filled());
    for payload in [
        note(&reply_by(&alice(), "another", 1)),
        vote_by(&carol(), &alice(), false, 1),
        vote_by(&alice(), &alice(), true, 1),
        hidden(&thread, "spam"),
        banned(&bob(), 1),
    ] {
        let sent = p.send(&s, payload.clone());
        assert!(sent != s, "{payload:?}");
        assert!(sent == p.merge(&s, &sent), "{payload:?}");
        assert!(sent == p.send(&sent, payload), "sending twice changes it");
    }
}

#[test]
fn forged_records_are_refused() {
    let (p, (s, [thread, _])) = (profile(), filled());
    p.refuses(&s, "note by another", note(&reply_by(&bob(), "mine", 1)));
    let mut x = thread.clone();
    x.head.start = "changed".into();
    p.refuses(&s, "changed note", note(&x));
    let mut x = thread_by(&alice(), "honest", 1);
    x.credential = bob().credential;
    p.refuses(&s, "borrowed credential", note(&x));
    for (why, by) in cheats() {
        p.refuses(&s, why, vote_by(&by, &alice(), true, 1));
    }
    p.refuses(&s, "about another", vote_by(&carol(), &bob(), true, 1));
    let x = vote(&carol(), VoteTarget::Post(thread.post_id()), true, 1);
    p.refuses(&s, "vote on a post", Vote(x));
    let mut x = vote(&carol(), VoteTarget::Author(alice().id()), true, 1);
    x.approve = false;
    p.refuses(&s, "changed vote", Vote(x));
    let x = ban(&bob().key, carol().id(), 1, "spam");
    p.refuses(&s, "banned by a member", Ban(x));
    let x = hide(&bob().key, thread.post_id(), 1, "spam");
    p.refuses(&s, "hidden by a member", Tombstone(x));

    let mut bad = s.clone();
    bad.notes.insert(id(9), thread);
    p.refuses_copy(&s, "note in the wrong place", &bad);
    let mut bad = s.clone();
    let v = bad.votes[&bob().id()].clone();
    bad.votes.insert(carol().id(), v);
    p.refuses_copy(&s, "vote in the wrong place", &bad);
}

#[test]
fn a_ban_removes_votes_and_replies() {
    let (p, (s, [thread, reply])) = (profile(), filled());
    let after = p.send(&s, banned(&bob(), 1));
    assert!(after.votes.is_empty());
    assert!(p.send(&after, vote_by(&bob(), &alice(), true, 9)) == after);
    assert!(p.exchange(&after, &s) == after);
    let after = p.send(&s, banned(&alice(), 1));
    assert_eq!(
        after.notes.into_keys().collect::<Vec<_>>(),
        [thread.post_id()]
    );
    let after = p.send(&s, hidden(&reply, "spam"));
    assert!(!after.notes.contains_key(&reply.post_id()));
}

#[test]
fn a_banned_issuer_takes_votes_and_replies_along() {
    let stolen = key(77);
    let ban_all = |keep: &[Id]| {
        let issuer = freechan_tools::public(&stolen);
        Ban(ban_issuer(&admin(), issuer, keep, 1, "stolen"))
    };
    let (p, (s, [thread, reply])) = (profile(), filled());
    // Alice wrote once more, through the other issuer.
    let theirs = reply_by(&member_of(&stolen, 10), "by the thief", 3);
    let s = p.send(&s, note(&theirs));
    let s = p.send(&s, vote_by(&member_of(&stolen, 12), &alice(), true, 1));
    let after = p.send(&s, ban_all(&[]));
    assert!(after
        .notes
        .keys()
        .all(|id| [thread.post_id(), reply.post_id()].contains(id)));
    assert_eq!((after.notes.len(), after.votes.len()), (2, 1));
    // A copy that still holds the vote is not settled.
    let mut copy = after;
    copy.votes = s.votes.clone();
    assert!(!p.accepts(&copy));
    let kept = p.send(&s, ban_all(&[alice().id(), carol().id()]));
    assert_eq!((kept.notes.len(), kept.votes.len()), (3, 2));
}

#[test]
fn a_vote_through_a_banned_issuer_never_replaces_another() {
    let stolen = key(77);
    let (p, (s, _)) = (profile(), filled());
    let newer = slip_in(&s, vote_by(&member_of(&stolen, 11), &alice(), false, 2));
    let ban = ban_issuer(&admin(), freechan_tools::public(&stolen), &[], 1, "stolen");
    let banned = p.send(&s, Ban(ban));
    assert_eq!(banned.votes.len(), 1);
    assert!(p.exchange(&banned, &newer) == banned);
}

#[test]
fn copies_agree_on_two_records_for_the_same_thing() {
    let (p, (s, [thread, _])) = (profile(), filled());
    let with = |payload| p.send(&s, payload);
    let votes = |up, ts| with(vote_by(&bob(), &alice(), up, ts));
    let both = p.exchange(&votes(true, 5), &votes(false, 6));
    assert!(!both.votes[&bob().id()].approve);
    p.exchange(&votes(true, 5), &votes(false, 5));
    p.exchange(&with(hidden(&thread, "a")), &with(hidden(&thread, "b")));
    let again = admitted_again(&alice());
    let empty = Profile::default();
    let [a, b] = [alice(), again].map(|by| p.send(&empty, note(&thread_by(&by, "x", 1))));
    assert!(a != b);
    p.exchange(&a, &b);
}

/// Threads and replies do not push each other out.
#[test]
fn a_full_profile_keeps_the_newest_notes() {
    let p = profile();
    let mut s = Profile::default();
    for i in 1..MAX_NOTES {
        for n in [
            thread_by(&alice(), &format!("{i}"), 100),
            reply_by(&alice(), &format!("{i}"), 100),
        ] {
            s.notes.insert(n.post_id(), n);
        }
    }
    let first = thread_by(&alice(), "the first", 1);
    let s = p.send_all(&s, [&first, &reply_by(&alice(), "a reply", 1)].map(note));
    assert_eq!(s.notes.len(), 2 * MAX_NOTES);
    let more = p.send(&s, note(&reply_by(&alice(), "another", 200)));
    assert_eq!(more.notes.len(), 2 * MAX_NOTES);
    assert!(more.notes.contains_key(&first.post_id()));
    let other = p.send(&s, note(&thread_by(&alice(), "another", 200)));
    assert!(!other.notes.contains_key(&first.post_id()));
    let both = p.exchange(&more, &other);
    assert_eq!(both.notes.len(), 2 * MAX_NOTES);
}

#[test]
fn copies_agree_however_they_meet() {
    let p = profile();
    let mut events = vec![];
    let mut first = None;
    for i in 0..6 {
        let thread = thread_by(&alice(), &format!("thread {i}"), i);
        events.push(note(&thread));
        events.push(note(&reply_by(&alice(), &format!("reply {i}"), i)));
        events.push(vote_by(&bob(), &alice(), i % 2 == 0, i / 2));
        events.push(vote_by(&carol(), &alice(), i % 3 == 0, i / 2));
        first.get_or_insert(thread);
    }
    let first = first.unwrap();
    events.extend([hidden(&first, "a"), hidden(&first, "b")]);
    events.extend([banned(&alice(), 1), banned(&bob(), 1), banned(&bob(), 2)]);
    for seed in 1..4 {
        p.agrees_however_copies_meet(&Profile::default(), &events, seed);
    }
}
