//! Tests of the reputation box.

use ed25519_dalek::SigningKey;
use freechan_client::Member;
use freechan_common::{v2::*, Id};
use freechan_reputation::*;
use freechan_tools::{admit, ban, ban_issuer, certify, hide, public, testing::*};
use DeltaPayload::{Ban, Opinions};

type Reputation = ReputationState;

fn alice() -> Member {
    member(10)
}
fn bob() -> Member {
    member(11)
}
fn carol() -> Member {
    member(12)
}

fn settings() -> TestBox<ReputationParams> {
    TestBox(ReputationParams {
        admin_pubkey: public(&admin()),
        board_tag: "test".into(),
    })
}

fn opinions(by: &Member, about: &[(&Member, Opinion)], ts: i64) -> DeltaPayload {
    let lines = about.iter().map(|(member, line)| (member.id(), *line));
    Opinions(by.ballot(None, lines.collect(), ts))
}

fn banned(member: &Member, timestamp: i64) -> DeltaPayload {
    Ban(ban(&admin(), member.id(), timestamp, "spam"))
}

/// Bob likes Alice, and Alice dislikes Bob.
fn filled() -> Reputation {
    let all = [
        opinions(&bob(), &[(&alice(), (3, 1))], 1),
        opinions(&alice(), &[(&bob(), (0, 2))], 1),
    ];
    settings().send_all(&Reputation::default(), all)
}

#[test]
fn honest_records_are_accepted() {
    let (p, s) = (settings(), filled());
    for payload in [
        opinions(&carol(), &[(&alice(), (1, 0)), (&bob(), (0, 1))], 1),
        opinions(&bob(), &[], 2),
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
    let (p, s) = (settings(), filled());
    let honest = || bob().ballot(None, [(alice().id(), (3, 1))].into(), 5);
    let mut x = honest();
    x.lines.insert(alice().id(), (3, 0));
    p.refuses(&s, "changed line", Opinions(x));
    let mut x = honest();
    x.ts = 6;
    p.refuses(&s, "newer ballot", Opinions(x));
    let x = opinions(&bob(), &[(&bob(), (1, 0))], 5);
    p.refuses(&s, "about themselves", x);
    for (why, by) in cheats() {
        p.refuses(&s, why, opinions(&by, &[(&alice(), (1, 0))], 5));
    }
    let x = bob().ballot(Some(&alice().id()), honest().lines, 5);
    p.refuses(&s, "for a thread", Opinions(x));
    let x = bob().ballot(None, [(alice().id(), true)].into(), 5);
    assert!(p.try_send(&s, DeltaPayload::Ballot(x)).is_err());
    let x = ban(&bob().key, carol().id(), 1, "spam");
    p.refuses(&s, "banned by a member", Ban(x));
    let x = hide(&admin(), alice().id(), 1, "spam");
    assert!(p.try_send(&s, DeltaPayload::Tombstone(x)).is_err());

    let mut bad = s.clone();
    bad.ballots.insert(carol().id(), honest());
    p.refuses_copy(&s, "ballot in the wrong place", &bad);
}

#[test]
fn a_ballot_has_only_so_many_lines() {
    let p = settings();
    let ballot = |count| {
        let lines = (0..count).map(|i| (Id::new([i as u8; 32]), (1, 0)));
        Opinions(bob().ballot(None, lines.collect(), 1))
    };
    let empty = Reputation::default();
    assert_eq!(p.send(&empty, ballot(MAX_LINES)).ballots.len(), 1);
    p.refuses(&empty, "too many lines", ballot(MAX_LINES + 1));
}

#[test]
fn a_ban_removes_the_ballot_of_the_member() {
    let (p, s) = (settings(), filled());
    let after = p.send(&s, banned(&bob(), 1));
    assert_eq!(
        after.ballots.keys().collect::<Vec<_>>(),
        [&alice().id()],
        "what others think of the member stays"
    );
    assert!(p.send(&after, opinions(&bob(), &[], 9)) == after);
    assert!(p.exchange(&after, &s) == after);
}

#[test]
fn the_newest_ballot_counts_but_never_one_through_a_banned_issuer() {
    let (p, s) = (settings(), filled());
    let newer = p.send(&s, opinions(&bob(), &[], 2));
    assert!(p.exchange(&s, &newer) == newer);

    let stolen = key(77);
    let theirs = slip_in(&s, opinions(&member_of(&stolen, 11), &[], 3));
    assert!(p.accepts(&theirs));
    let ban = ban_issuer(&admin(), public(&stolen), &[], 1, "stolen");
    let banned = p.send(&s, Ban(ban));
    assert!(p.exchange(&banned, &theirs) == banned);
}

/// Members that joined one after the other, one each day.
fn joined(day: usize) -> Member {
    let key = SigningKey::from_bytes(&std::array::from_fn(|i| (day >> (8 * i.min(3))) as u8));
    let approval = approved(&issuer()).approval;
    let since = 86400 * day as i64;
    admit(public(&admin()), &issuer(), &approval, key, since)
}

/// The member of the last place has two certificates. With the older one, they fit.
#[test]
fn a_full_box_keeps_those_who_joined_first() {
    let p = settings();
    let mut s = Reputation::default();
    for day in 1..MAX_BALLOTS {
        let ballot = joined(day).ballot(None, Default::default(), 1);
        s.ballots.insert(ballot.voter, ballot);
    }
    let last = MAX_BALLOTS + 10;
    let cast = |by: &Member, ts| p.send(&s, opinions(by, &[], ts));
    let (early, late) = (cast(&joined(last), 1), cast(&joined(last + 1), 1));
    assert_eq!(early.ballots.len(), MAX_BALLOTS);
    assert!(p.exchange(&early, &late) == early);
    let mut over = early.clone();
    over.ballots.extend(late.ballots.clone());
    assert!(!p.accepts(&over));

    let mut again = joined(last);
    let since = 86400 * (last as i64 + 5);
    let certificate = certify(&issuer(), &again.id(), since, Id::default());
    again.credential.certificate = certificate.unwrap();
    let newer = cast(&again, 2);
    assert_eq!(newer.ballots.len(), MAX_BALLOTS);
    let copies = [early.clone(), late, newer];
    let orders = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    for order in orders {
        let all = order.map(|i| copies[i].clone());
        let end = p.settled(Reputation::default(), &all);
        assert!(end == early, "{order:?}");
    }
}

#[test]
fn copies_agree_however_they_meet() {
    let stolen = key(77);
    let members = [alice(), bob(), carol(), member_of(&stolen, 11)];
    let mut events = vec![opinions(&admitted_again(&alice()), &[], 9)];
    for (i, by) in members.iter().enumerate() {
        for n in 0..3 {
            let about = [(&member(20), (n, 1)), (&member(21), (1, i as u32))];
            events.push(opinions(by, &about, n as i64 / 2));
        }
    }
    let thief = public(&stolen);
    events.extend([banned(&carol(), 1), banned(&carol(), 2)]);
    events.push(Ban(ban_issuer(&admin(), thief, &[bob().id()], 1, "x")));
    events.push(Ban(ban_issuer(&admin(), thief, &[], 2, "x")));
    for seed in 1..4 {
        settings().agrees_however_copies_meet(&Reputation::default(), &events, seed);
    }
}
