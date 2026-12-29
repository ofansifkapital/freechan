//! What votes mean, and casting them on a stand-in for a Freenet node.

mod node;

use freechan_client::*;
use freechan_common::{v2::*, Sig};
use freechan_index::IndexState;
use freechan_reputation::ReputationState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{admit, ban, tag_list, testing::*};
use node::{Trouble::*, *};
use std::{cell::Cell, mem::replace};

// ─── What they mean ──────────────────────────────────────────────────

/// A thread by member 1, with replies by the members 2 and 3.
fn thread() -> (ThreadShardState, [Id; 3]) {
    let first = first_post(&member(1), "first", 10, &["books"]);
    let id = first.post_id();
    let replies = [(2, 20), (3, 30)].map(|(by, date)| reply(&member(by), id, "answer", date));
    let ids = [id, replies[0].post_id(), replies[1].post_id()];
    let thread = ThreadShardState {
        op: Some(first),
        replies: replies.into_iter().map(|p| (p.post_id(), p)).collect(),
        ..Default::default()
    };
    (thread, ids)
}

fn cast(thread: &mut ThreadShardState, by: u8, votes: &[(Id, bool)]) {
    let id = thread.op.as_ref().unwrap().post_id();
    let ballot = member(by).ballot(Some(&id), votes.iter().copied().collect(), 1);
    thread.ballots.insert(ballot.voter, ballot);
}

/// What the members from 100 on say about member 50.
fn judged_by(lines: impl IntoIterator<Item = Opinion>) -> ReputationState {
    let mut all = ReputationState::default();
    for (by, line) in (100..).zip(lines) {
        let ballot = member(by).ballot(None, [(member(50).id(), line)].into(), 1);
        all.ballots.insert(ballot.voter, ballot);
    }
    all
}

#[test]
fn a_vote_weighs_more_when_many_members_like_the_voter() {
    let weight = |good: usize, junk: usize| {
        // However often each of them voted.
        let lines = [vec![(9, 1); good], vec![(1, 2); junk], vec![(3, 3); 7]];
        weights(&judged_by(lines.concat())).of(&member(50).id())
    };
    let cases = [
        (0, 0),
        (4, 0),
        (5, 0),
        (8, 4),
        (19, 0),
        (20, 0),
        (25, 6),
        (30, 10),
        (3, 9),
    ];
    let weighed = cases.map(|(good, junk)| weight(good, junk));
    assert_eq!(weighed, [1, 1, 2, 1, 2, 3, 2, 3, 1]);
    assert_eq!(weights(&ReputationState::default()).of(&member(9).id()), 1);
}

#[test]
fn a_score_leaves_out_votes_on_own_posts_and_on_posts_that_are_not_here() {
    let (mut thread, [first, two, three]) = thread();
    cast(&mut thread, 50, &[(two, true), (three, false)]);
    cast(
        &mut thread,
        2,
        &[(two, true), (first, true), (Id::new([9; 32]), true)],
    );
    cast(&mut thread, 1, &[(first, true), (three, false)]);
    let weights = weights(&judged_by(vec![(1, 0); 5]));
    let scores = scores(&thread, &weights);
    let score = |good, junk| Score { good, junk };
    assert_eq!(scores.len(), 3);
    assert_eq!(scores[&two], score(2, 0));
    assert_eq!(scores[&first], score(1, 0));
    assert_eq!(scores[&three], score(0, 3));
}

#[test]
fn a_post_folds_when_the_votes_against_it_lead_by_five() {
    let folded = |good, junk| Score { good, junk }.is_folded();
    let cases = [
        folded(0, 4),
        folded(0, 5),
        folded(3, 7),
        folded(3, 8),
        folded(9, 2),
    ];
    assert_eq!(cases, [false, true, false, true, false]);
}

#[test]
fn the_best_reply_stands_before_the_newest() {
    let (mut thread, [first, two, three]) = thread();
    let mut index = IndexState::default();
    let first_note = thread.op.as_ref().unwrap().note();
    let notes = thread
        .replies
        .values()
        .map(PostV2::note)
        .chain([first_note]);
    index.notes = notes.map(|n| (n.post_id(), n)).collect();
    let newest = reply(&member(4), first, "newest", 40).note();
    index.notes.insert(newest.post_id(), newest.clone());
    let row = listing(&List::Front, &index, 100).threads.remove(0);
    let shown = |thread: &ThreadShardState| {
        let page = thread_page(first, thread, &Weights::default()).unwrap();
        let lines = best_and_newest(&row, Some(&page));
        lines.iter().map(|line| line.post).collect::<Vec<_>>()
    };
    let two_newest = [three, newest.post_id()];
    assert_eq!(shown(&thread), two_newest);
    assert_eq!(best_and_newest(&row, None), row.newest);
    // As many for it as against it.
    cast(&mut thread, 60, &[(two, true), (first, true)]);
    cast(&mut thread, 61, &[(two, false)]);
    assert_eq!(shown(&thread), two_newest);
    cast(&mut thread, 61, &[(two, true), (three, true)]);
    assert_eq!(shown(&thread), [two, newest.post_id()]);
    // Of two equals the older one.
    cast(&mut thread, 62, &[(three, true)]);
    assert_eq!(shown(&thread), [two, newest.post_id()]);
    cast(&mut thread, 63, &[(three, true)]);
    assert_eq!(shown(&thread), two_newest);
    // Not one that the admin hid.
    let hidden = freechan_tools::hide(&admin(), three, 1, "spam");
    thread.moderation.hidden.insert(three, hidden);
    assert_eq!(shown(&thread), [two, newest.post_id()]);
}

// ─── Casting them ────────────────────────────────────────────────────

/// Member 1 has two threads on this board, and member 2 a reply in the first.
async fn posts(server: &str, board: &Board, code: Code) -> [PostRef; 3] {
    let n = &mut Node::connect(server).await.unwrap();
    let front = IndexState {
        tags: Some(tag_list(&admin(), 1, &["books"])),
        ..Default::default()
    };
    let code = async |p| Ok(code_of(p, code));
    deliver(n, board, &code, &List::Front, &front)
        .await
        .unwrap();
    let [one, two] =
        ["one", "two"].map(|text| first_post(&member(1), text, 1_798_000_000, &["books"]));
    let answer = reply(&member(2), one.post_id(), "answer", 1_798_000_001);
    for post in [&one, &two, &answer] {
        send(n, board, code, post).await.unwrap();
    }
    [&one, &two, &answer].map(|post| PostRef {
        post_id: post.post_id(),
        thread_id: post.note().thread_id(),
    })
}
type Code = &'static str;

struct Voter {
    node: Node,
    board: Board,
    member: Member,
    tally: Tally,
}

impl Voter {
    async fn new(server: &str, member: Member) -> Self {
        Self {
            node: Node::connect(server).await.unwrap(),
            board: new_board(),
            member,
            tally: Tally::default(),
        }
    }

    /// Both steps, as a client takes them.
    async fn vote(&mut self, at: &PostRef, choice: Option<bool>) -> Result<(), String> {
        let (node, board, by) = (&mut self.node, &self.board, &self.member);
        let tally = &mut self.tally;
        vote(node, board, code2, by, (at, choice), tally, 1_798_000_100).await?;
        judge(node, board, code2, by, tally, 1_798_000_100).await
    }

    async fn votes(&mut self, thread: Id) -> Vec<(Id, bool)> {
        let address = *self.board.thread(thread).id();
        let held: ThreadShardState = self.node.read(&address).await.unwrap().unwrap();
        let ballot = held.ballots.get(&self.member.id());
        ballot.map_or(vec![], |b| b.lines.clone().into_iter().collect())
    }

    async fn opinions(&mut self) -> Vec<(Id, Opinion)> {
        let address = *ReputationBox.address(&self.board).id();
        let held: Option<ReputationState> = self.node.read(&address).await.unwrap();
        let ballot = held.and_then(|held| held.ballots.get(&self.member.id()).cloned());
        ballot.map_or(vec![], |b| b.lines.into_iter().collect())
    }
}

#[tokio::test]
async fn a_vote_goes_to_the_thread_and_to_the_reputation_box() {
    let (server, _store) = node().await;
    let [one, two, answer] = posts(&server, &new_board(), "2").await;
    let mut by = Voter::new(&server, member(3)).await;
    let [first, second] = [member(1).id(), member(2).id()];
    let sorted = |mut all: Vec<(Id, Opinion)>| {
        all.sort();
        all
    };

    by.vote(&one, Some(true)).await.unwrap();
    by.vote(&two, Some(true)).await.unwrap();
    by.vote(&answer, Some(false)).await.unwrap();
    let mut both = vec![(one.post_id, true), (answer.post_id, false)];
    both.sort();
    assert_eq!(by.votes(one.thread_id).await, both);
    let expected = sorted(vec![(first, (2, 0)), (second, (0, 1))]);
    assert_eq!(sorted(by.opinions().await), expected);

    // The same vote again changes nothing.
    by.vote(&two, Some(true)).await.unwrap();
    assert_eq!(sorted(by.opinions().await), expected);

    by.vote(&one, Some(false)).await.unwrap();
    by.vote(&answer, None).await.unwrap();
    assert_eq!(by.votes(one.thread_id).await, [(one.post_id, false)]);
    assert_eq!(by.opinions().await, [(first, (1, 1))]);
}

#[tokio::test]
async fn a_vote_that_cannot_count_is_refused_with_the_reason() {
    let (server, _store) = node().await;
    let [one, two, answer] = posts(&server, &new_board(), "2").await;
    let why = |result: Result<(), String>| result.unwrap_err();
    let mut author = Voter::new(&server, member(2)).await;
    let own = why(author.vote(&answer, Some(true)).await);
    assert!(own.contains("your own post"), "{own}");
    let lost = PostRef {
        post_id: Id::new([9; 32]),
        ..one
    };
    let lost = why(author.vote(&lost, Some(true)).await);
    assert!(lost.contains("cannot find this post"), "{lost}");

    // Two certificates.
    let mut by = Voter::new(&server, member(3)).await;
    by.vote(&one, Some(true)).await.unwrap();
    let mut again = Voter::new(&server, admitted_again(&member(3))).await;
    let older = why(again.vote(&answer, Some(true)).await);
    assert!(older.contains("older SkeletonKey"), "{older}");
    // Nor does its ballot in the reputation box count, and trying again would not help.
    let older = why(again.vote(&two, Some(true)).await);
    assert!(older.contains("older SkeletonKey"), "{older}");
    assert!(again.tally.is_empty());
    assert_eq!(by.opinions().await, [(member(1).id(), (1, 0))]);

    // The ban is only on the front page, and the vote does not get as far as the thread.
    let ban = DeltaPayload::Ban(ban(&admin(), member(3).id(), 1, "spam"));
    let ban = IndexState::from_change(ban).unwrap();
    let (node, board) = (&mut by.node, new_board());
    deliver(node, &board, &code2, &List::Front, &ban)
        .await
        .unwrap();
    let banned = why(by.vote(&answer, Some(true)).await);
    assert!(banned.contains("banned"), "{banned}");
    // Whoever votes next brings it along.
    author.vote(&one, Some(true)).await.unwrap();
    assert_eq!(by.votes(one.thread_id).await, []);
    assert_eq!(by.opinions().await, []);
}

/// The first vote after the move from a board without ballots.
#[tokio::test]
async fn the_first_vote_carries_the_thread_and_makes_the_reputation_box() {
    let (server, _store) = node().await;
    let [one, _, answer] = posts(&server, &old_board(), "1").await;
    let mut by = Voter::new(&server, member(3)).await;
    by.vote(&answer, Some(true)).await.unwrap();
    assert_eq!(by.votes(one.thread_id).await, [(answer.post_id, true)]);
    assert_eq!(by.opinions().await, [(member(2).id(), (1, 0))]);
}

#[tokio::test]
async fn a_vote_counts_once_when_the_reputation_box_took_it_but_the_answer_was_lost() {
    let (server, _store) = node().await;
    let [one, two, answer] = posts(&server, &new_board(), "2").await;
    let mut by = Voter::new(&server, member(3)).await;
    by.vote(&two, Some(true)).await.unwrap();
    // The first change is for the thread.
    let good = replace(&mut by.node, bad_line(&server, true, 1, NoAnswer).await);
    by.vote(&one, Some(true)).await.unwrap_err();
    assert!(!by.tally.is_empty());
    by.node = good;
    // It goes along with the next vote.
    by.vote(&answer, Some(true)).await.unwrap();
    let mut both = [(member(1).id(), (2, 0)), (member(2).id(), (1, 0))];
    both.sort();
    assert_eq!(by.opinions().await, both);
}

/// The delegate does not answer the first time.
struct Fails(Member, Cell<bool>);

impl Signer for Fails {
    fn pass(&self) -> Pass {
        self.0.pass()
    }

    async fn sign_bytes(&self, namespace: &str, message: Vec<u8>) -> Result<Sig, String> {
        if self.1.replace(false) {
            return Err("no answer".into());
        }
        self.0.sign_bytes(namespace, message).await
    }
}

#[tokio::test]
async fn a_vote_counts_once_when_a_signature_fails_before_the_ballot_arrives() {
    let (server, _store) = node().await;
    let [one, two, _] = posts(&server, &new_board(), "2").await;
    let mut by = Voter::new(&server, member(3)).await;
    by.vote(&two, Some(true)).await.unwrap();
    let good = replace(&mut by.node, bad_line(&server, true, 1, LeftOut).await);
    by.vote(&one, Some(true)).await.unwrap_err();
    by.node = good;
    let signer = Fails(member(3), Cell::new(true));
    let (node, board, tally) = (&mut by.node, &by.board, &mut by.tally);
    judge(node, board, code2, &signer, tally, 1_798_000_100)
        .await
        .unwrap_err();
    // The ballot of the first time, which was slow.
    let late = member(3).ballot(None, [(member(1).id(), (2, 0))].into(), 1_798_000_100_000);
    let late = ReputationState {
        ballots: [(late.voter, late)].into(),
        ..Default::default()
    };
    deliver(node, board, &code2, &ReputationBox, &late)
        .await
        .unwrap();
    judge(node, board, code2, &signer, tally, 1_798_000_100)
        .await
        .unwrap();
    assert_eq!(by.opinions().await, [(member(1).id(), (2, 0))]);
}

#[tokio::test]
async fn a_vote_counts_once_when_two_ballots_were_slow() {
    let (server, _store) = node().await;
    let [one, two, answer] = posts(&server, &new_board(), "2").await;
    let mut by = Voter::new(&server, member(3)).await;
    by.vote(&two, Some(true)).await.unwrap();
    let good = replace(&mut by.node, bad_line(&server, true, 1, LeftOut).await);
    by.vote(&one, Some(true)).await.unwrap_err();
    by.node = bad_line(&server, true, 0, LeftOut).await;
    let signer = member(3);
    let (node, board, tally) = (&mut by.node, &by.board, &mut by.tally);
    judge(node, board, code2, &signer, tally, 1_798_000_105)
        .await
        .unwrap_err();
    by.node = good;
    let late = member(3).ballot(None, [(member(1).id(), (2, 0))].into(), 1_798_000_100_000);
    let late = ReputationState {
        ballots: [(late.voter, late)].into(),
        ..Default::default()
    };
    let (node, board, tally) = (&mut by.node, &by.board, &mut by.tally);
    deliver(node, board, &code2, &ReputationBox, &late)
        .await
        .unwrap();
    judge(node, board, code2, &signer, tally, 1_798_000_110)
        .await
        .unwrap();
    assert_eq!(by.opinions().await, [(member(1).id(), (2, 0))]);
    // It must not take the next vote for one that is there already.
    by.vote(&answer, Some(true)).await.unwrap();
    let mut both = [(member(1).id(), (2, 0)), (member(2).id(), (1, 0))];
    both.sort();
    assert_eq!(by.opinions().await, both);
}

#[tokio::test]
async fn a_vote_counts_once_when_three_ballots_were_slow() {
    let (server, _store) = node().await;
    let [one, two, answer] = posts(&server, &new_board(), "2").await;
    let signer = member(3);
    let mut by = Voter::new(&server, member(3)).await;
    by.vote(&two, Some(true)).await.unwrap();
    let late = |lines: &[(Id, Opinion)], ts| {
        let ballot = member(3).ballot(None, lines.iter().copied().collect(), ts);
        ReputationState {
            ballots: [(ballot.voter, ballot)].into(),
            ..Default::default()
        }
    };
    let (m1, m2) = (member(1).id(), member(2).id());
    // First: a vote on `one`, slow.
    let good = replace(&mut by.node, bad_line(&server, true, 1, LeftOut).await);
    by.vote(&one, Some(true)).await.unwrap_err();
    // Second: with a vote on `answer`, slow too.
    by.node = bad_line(&server, true, 1, LeftOut).await;
    let (n, b, t) = (&mut by.node, &by.board, &mut by.tally);
    vote(
        n,
        b,
        code2,
        &signer,
        (&answer, Some(true)),
        t,
        1_798_000_105,
    )
    .await
    .unwrap();
    judge(n, b, code2, &signer, t, 1_798_000_105)
        .await
        .unwrap_err();
    // The first arrives, and the third is slow.
    let mut node = good;
    deliver(
        &mut node,
        b,
        &code2,
        &ReputationBox,
        &late(&[(m1, (2, 0))], 1_798_000_100_000),
    )
    .await
    .unwrap();
    by.node = bad_line(&server, true, 0, LeftOut).await;
    judge(&mut by.node, b, code2, &signer, t, 1_798_000_110)
        .await
        .unwrap_err();
    // The second arrives.
    let second = late(&[(m1, (2, 0)), (m2, (1, 0))], 1_798_000_105_000);
    deliver(&mut node, b, &code2, &ReputationBox, &second)
        .await
        .unwrap();
    judge(&mut node, b, code2, &signer, t, 1_798_000_115)
        .await
        .unwrap();
    by.node = node;
    let mut want = [(m1, (2, 0)), (m2, (1, 0))];
    want.sort();
    assert_eq!(by.opinions().await, want);
}

#[tokio::test]
async fn a_slow_first_ballot_does_not_take_the_place_of_the_next() {
    let (m1, m2) = (member(1).id(), member(2).id());
    // Of two with the same date, one of these orders would lose the second.
    for first_author in [m1, m2] {
        let (server, _store) = node().await;
        let [one, _, answer] = posts(&server, &new_board(), "2").await;
        let (first, second) = match first_author == m1 {
            true => (one, answer),
            false => (answer, one),
        };
        let mut by = Voter::new(&server, member(3)).await;
        let good = replace(&mut by.node, bad_line(&server, true, 1, LeftOut).await);
        by.vote(&first, Some(true)).await.unwrap_err();
        by.node = good;
        by.vote(&second, Some(true)).await.unwrap();
        let slow = member(3).ballot(None, [(first_author, (1, 0))].into(), 0);
        let slow = ReputationState {
            ballots: [(slow.voter, slow)].into(),
            ..Default::default()
        };
        let (node, board) = (&mut by.node, &by.board);
        deliver(node, board, &code2, &ReputationBox, &slow)
            .await
            .unwrap();
        let mut both = [(m1, (1, 0)), (m2, (1, 0))];
        both.sort();
        assert_eq!(by.opinions().await, both);
    }
}

#[tokio::test]
async fn a_vote_that_the_thread_took_without_an_answer_counts_after_the_next_click() {
    let (server, _store) = node().await;
    let [one, ..] = posts(&server, &new_board(), "2").await;
    let first = member(1).id();
    // Either the answer to the change is lost, or that to the check, after the front page and the thread.
    for (by, changes, n) in [(3, true, 0), (4, false, 2)] {
        let mut by = Voter::new(&server, member(by)).await;
        let good = replace(&mut by.node, bad_line(&server, changes, n, NoAnswer).await);
        by.vote(&one, Some(true)).await.unwrap_err();
        by.node = good;
        assert_eq!(by.votes(one.thread_id).await, [(one.post_id, true)]);
        assert_eq!(by.opinions().await, []);
        by.vote(&one, Some(true)).await.unwrap();
        assert_eq!(by.opinions().await, [(first, (1, 0))]);
        by.vote(&one, None).await.unwrap();
        assert_eq!(by.opinions().await, []);
    }
}

#[tokio::test]
async fn a_ballot_that_a_box_leaves_out_is_noticed() {
    let (server, _store) = node().await;
    let [one, two, answer] = posts(&server, &new_board(), "2").await;
    let mut by = Voter::new(&server, member(3)).await;
    by.vote(&two, Some(true)).await.unwrap();
    // So both boxes have an older ballot of this member.
    by.vote(&answer, Some(true)).await.unwrap();
    by.vote(&answer, None).await.unwrap();
    let good = replace(&mut by.node, bad_line(&server, true, 0, LeftOut).await);
    let why = by.vote(&one, Some(true)).await.unwrap_err();
    assert!(why.contains("did not take the vote"), "{why}");
    assert!(by.tally.is_empty());
    by.node = bad_line(&server, true, 1, LeftOut).await;
    by.vote(&one, Some(true)).await.unwrap_err();
    assert!(!by.tally.is_empty());
    by.node = good;
    by.vote(&one, Some(true)).await.unwrap();
    assert_eq!(by.opinions().await, [(member(1).id(), (2, 0))]);
}

/// Somebody made the new reputation box before anyone carried the older one, for example with a ban.
#[tokio::test]
async fn an_older_ballot_in_the_reputation_box_is_not_lost_after_a_move() {
    let (server, _store) = node().await;
    let [one, two, _] = posts(&server, &new_board(), "2").await;
    let mut by = Voter::new(&server, member(3)).await;
    let lines = (20..60).map(|n| (member(n).id(), (1, 0))).collect();
    let old = by.member.ballot(None, lines, 1_798_000_000_000);
    let old = ReputationState {
        ballots: [(old.voter, old)].into(),
        ..Default::default()
    };
    deliver(&mut by.node, &by.board, &code2, &ReputationBox, &old)
        .await
        .unwrap();
    by.board.earlier.insert(0, by.board.contracts.clone());
    by.board.contracts.reputation = contracts("3").reputation;
    let code = async |p| Ok(code_of(p, if p == "reputation" { "3" } else { "2" }));
    let ban = DeltaPayload::Ban(ban(&admin(), member(9).id(), 1, "spam"));
    let ban = ReputationState::from_change(ban).unwrap();
    deliver(&mut by.node, &by.board, &code, &ReputationBox, &ban)
        .await
        .unwrap();
    for (at, now) in [(one, 1_798_000_100), (two, 1_798_000_200)] {
        let (node, board, tally) = (&mut by.node, &by.board, &mut by.tally);
        vote(node, board, code, &by.member, (&at, Some(true)), tally, now)
            .await
            .unwrap();
        judge(node, board, code, &by.member, tally, now)
            .await
            .unwrap();
    }
    let all = by.opinions().await;
    assert_eq!(all.len(), 41);
    assert!(all.contains(&(member(1).id(), (2, 0))));
}

#[tokio::test]
async fn a_member_who_comes_after_the_last_ballot_hears_why() {
    let (server, _store) = node().await;
    let [one, ..] = posts(&server, &new_board(), "2").await;
    // The day after all others.
    let mut late = Voter::new(&server, admitted_again(&member(3))).await;
    let approval = &late.member.credential.approval;
    let others = (0..MAX_BALLOTS as u32).map(|n| {
        let mut seed = [77; 32];
        seed[..4].copy_from_slice(&n.to_le_bytes());
        let key = ed25519_dalek::SigningKey::from_bytes(&seed);
        admit(late.member.board, &issuer(), approval, key, 0)
    });
    let others: Vec<Member> = others.collect();
    let judged = others.iter().map(|by| {
        let ballot = by.ballot(None, [(member(1).id(), (1, 0))].into(), 1);
        (by.id(), ballot)
    });
    let full = ReputationState {
        ballots: judged.collect(),
        ..Default::default()
    };
    deliver(&mut late.node, &late.board, &code2, &ReputationBox, &full)
        .await
        .unwrap();
    let why = late.vote(&one, Some(true)).await.unwrap_err();
    assert!(why.contains("it is full"), "{why}");
    assert!(late.tally.is_empty());
    late.vote(&one, None).await.unwrap_err();

    let voted = others.iter().map(|by| {
        let ballot = by.ballot(Some(&one.thread_id), [(one.post_id, true)].into(), 1);
        (by.id(), ballot)
    });
    let full = ThreadShardState {
        ballots: voted.collect(),
        ..Default::default()
    };
    let thread = ThreadBox(one.thread_id);
    deliver(&mut late.node, &late.board, &code2, &thread, &full)
        .await
        .unwrap();
    let why = late.vote(&one, Some(true)).await.unwrap_err();
    assert!(why.contains("1000 members have voted"), "{why}");
}
