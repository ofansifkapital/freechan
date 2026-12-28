//! What votes mean, and casting them on a stand-in for a Freenet node.

mod node;

use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_reputation::ReputationState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{ban, tag_list, testing::*};
use node::*;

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
}

impl Voter {
    async fn new(server: &str, member: Member) -> Self {
        Self {
            node: Node::connect(server).await.unwrap(),
            board: new_board(),
            member,
        }
    }

    /// Both steps, as a client takes them.
    async fn vote(&mut self, at: &PostRef, choice: Option<bool>) -> Result<(), String> {
        let (node, board, by) = (&mut self.node, &self.board, &self.member);
        let judged = vote(node, board, code2, by, at, choice, 1_798_000_100).await?;
        judge(node, board, code2, by, &[judged], 1_798_000_100).await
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
    again.vote(&two, Some(true)).await.unwrap();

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
