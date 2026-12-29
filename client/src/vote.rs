//! What votes mean, and how to cast one.

use crate::{
    deliver, moved::read_whole, open, send::bans_and_tags, Board, Id, Node, Place, ReputationBox,
    Signer, ThreadBox,
};
use freechan_common::v2::{Opinion, PostRef, MAX_BALLOTS, MAX_LINES};
use freechan_common::Sig;
use freechan_reputation::ReputationState;
use freechan_thread_shard::ThreadShardState;
use std::collections::{BTreeMap, HashMap};

/// A vote weighs 1, and 1 more from each of these numbers on. They count the members who like the
/// posts of the voter, minus those who dislike them.
const STEPS: [i64; 2] = [5, 20];
/// A post starts folded when the votes against it outweigh those for it by this much. More than one
/// vote can weigh, so that nobody can do it alone.
const FOLD: u32 = 5;

/// How much the votes of each member weigh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Weights(HashMap<Id, u32>);

impl Weights {
    pub fn of(&self, member: &Id) -> u32 {
        self.0.get(member).copied().unwrap_or(1)
    }
}

/// Each member counts once for or against another, however often they voted.
pub fn weights(reputation: &ReputationState) -> Weights {
    let mut liked: HashMap<Id, i64> = HashMap::new();
    for ballot in reputation.ballots.values() {
        for (member, (good, junk)) in &ballot.lines {
            *liked.entry(*member).or_default() += good.cmp(junk) as i64;
        }
    }
    let weigh = |liked: i64| 1 + STEPS.iter().filter(|step| liked >= **step).count() as u32;
    Weights(liked.into_iter().map(|(m, n)| (m, weigh(n))).collect())
}

/// The weight of all votes for a post, and of those against it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Score {
    pub good: u32,
    pub junk: u32,
}

impl Score {
    /// Whether the post starts folded for everyone.
    pub fn is_folded(&self) -> bool {
        self.junk >= self.good + FOLD
    }
}

/// Of each post that has votes. Nobody has a say about their own.
pub fn scores(thread: &ThreadShardState, weights: &Weights) -> HashMap<Id, Score> {
    let mut scores: HashMap<Id, Score> = HashMap::new();
    for (voter, ballot) in &thread.ballots {
        for (post, good) in &ballot.lines {
            if author(thread, post).is_none_or(|author| author == *voter) {
                continue;
            }
            let score = scores.entry(*post).or_default();
            match good {
                true => score.good += weights.of(voter),
                false => score.junk += weights.of(voter),
            }
        }
    }
    scores
}

fn author(thread: &ThreadShardState, post: &Id) -> Option<Id> {
    let first = thread.op.as_ref().filter(|op| op.post_id() == *post);
    let post = first.or_else(|| thread.replies.get(post));
    post.map(|post| post.body.author)
}

/// What a vote changes for the author of the post.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Judged {
    author: Id,
    good: i32,
    junk: i32,
}

/// What the reputation box still lacks of the votes of one member. A connection can break when a
/// ballot has arrived and its answer has not, so this also remembers what may be there already.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    judged: Vec<Judged>,
    /// The ballots that went out and may still arrive: how many of these are on each, and its signature.
    sent: Vec<(usize, Sig)>,
    /// What the member thought of a post before a vote that may or may not be in its thread.
    unsure: HashMap<Id, Option<bool>>,
}

impl Tally {
    pub fn is_empty(&self) -> bool {
        self.judged.is_empty()
    }
}

/// Votes for a post (`true`) or against it, or takes the vote back. `code` is as in `send`, and `now`
/// in seconds. The errors are for the member to read. Then pass the tally on to `judge`.
pub async fn vote(
    node: &mut Node,
    board: &Board,
    code: impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    by: &impl Signer,
    (at, vote): (&PostRef, Option<bool>),
    tally: &mut Tally,
    now: i64,
) -> Result<(), String> {
    let pass = by.pass();
    let (bans, _) = bans_and_tags(node, board, &code, &pass.issuer, &pass.member).await?;
    let place = ThreadBox(at.thread_id);
    let held = open(node, board, &code, &place).await?;
    let held = held.ok_or("Freenet cannot find this thread.")?;
    let author = author(&held, &at.post_id).ok_or("Freenet cannot find this post.")?;
    if author == pass.member {
        return Err("This is your own post.".into());
    }
    let last = held.ballots.get(&pass.member);
    let mut lines = last.map(|last| last.lines.clone()).unwrap_or_default();
    let before = change_vote(&mut lines, &held, at.post_id, vote)?;
    let ts = after(last.map(|b| b.ts), 0, now);
    let ballot = by.sign_ballot(Some(&at.thread_id), lines, ts).await?;
    let before = *tally.unsure.entry(at.post_id).or_insert(before);
    let new = ThreadShardState {
        ballots: [(ballot.voter, ballot.clone())].into(),
        moderation: bans,
        ..Default::default()
    };
    deliver(node, board, &code, &place, &new).await?;

    // A box says nothing when it leaves a ballot out.
    let held: Option<ThreadShardState> = node.read(board.thread(at.thread_id).id()).await?;
    let held = held.ok_or("Freenet cannot find this thread.")?;
    match held.ballots.get(&ballot.voter) {
        Some(there) if there.credential.since() < ballot.credential.since() => {
            Err("You voted here with an older SkeletonKey. Only that one can change it.".into())
        }
        Some(there) if there.lines.get(&at.post_id).copied() == vote => {
            let one = |vote, side| (vote == Some(side)) as i32;
            tally.unsure.remove(&at.post_id);
            tally.judged.push(Judged {
                author,
                good: one(vote, true) - one(before, true),
                junk: one(vote, false) - one(before, false),
            });
            Ok(())
        }
        None if held.ballots.len() >= MAX_BALLOTS => Err(format!(
            "{MAX_BALLOTS} members have voted in this thread, which is the limit."
        )),
        _ => Err("The thread did not take the vote. Try again.".into()),
    }
}

/// Puts a vote on a ballot, and returns the last one about the same post.
fn change_vote(
    lines: &mut BTreeMap<Id, bool>,
    thread: &ThreadShardState,
    post: Id,
    vote: Option<bool>,
) -> Result<Option<bool>, String> {
    let before = lines.remove(&post);
    if lines.len() >= MAX_LINES {
        // Only now: a post that is not here may still arrive.
        lines.retain(|post, _| author(thread, post).is_some());
    }
    if let Some(vote) = vote {
        if lines.len() >= MAX_LINES {
            return Err(format!(
                "You have {MAX_LINES} votes in this thread, which is the limit. Take one back first."
            ));
        }
        lines.insert(post, vote);
    }
    Ok(before)
}

/// The date of a new ballot, in milliseconds. A second one in the same moment still counts. If the
/// last one was not found, the date is the number of `slow` ones that may still arrive: this one counts
/// before those, but if Freenet has an older one after all, that one stays.
fn after(last: Option<i64>, slow: usize, now: i64) -> i64 {
    last.map_or(slow as i64, |last| (now * 1000).max(last.saturating_add(1)))
}

/// Writes down in the reputation box what votes have changed. If this fails, the votes in the threads
/// still count. If the tally is not empty then, the client can try again.
pub async fn judge(
    node: &mut Node,
    board: &Board,
    code: impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    by: &impl Signer,
    tally: &mut Tally,
    now: i64,
) -> Result<(), String> {
    let pass = by.pass();
    let (bans, _) = bans_and_tags(node, board, &code, &pass.issuer, &pass.member).await?;
    let address = *ReputationBox.address(board).id();
    let mine = |held: Option<ReputationState>| held?.ballots.remove(&pass.member);
    let mut last = mine(node.read(&address).await?);
    if last.is_none() && board.before().any(|older| ReputationBox.exists(&older)) {
        // Others may have made the new box before anyone carried the older ones.
        last = mine(read_whole(node, board, &code, &ReputationBox, &bans).await?);
    }
    let arrived = |(_, sent): &&(usize, Sig)| last.as_ref().is_some_and(|b| b.signature == *sent);
    if let Some((count, _)) = tally.sent.iter().find(arrived).copied() {
        tally.judged.drain(..count);
        // A later one may still arrive.
        tally.sent.retain_mut(|(others, _)| {
            *others = others.saturating_sub(count);
            *others > 0
        });
    }
    if tally.judged.is_empty() {
        return Ok(());
    }
    let ts = after(last.as_ref().map(|last| last.ts), tally.sent.len(), now);
    let mut lines = last.map(|last| last.lines).unwrap_or_default();
    change_opinions(&mut lines, &tally.judged);
    let ballot = by.sign_ballot(None, lines, ts).await?;
    tally.sent.push((tally.judged.len(), ballot.signature));
    let new = ReputationState {
        ballots: [(ballot.voter, ballot.clone())].into(),
        moderation: bans,
    };
    deliver(node, board, &code, &ReputationBox, &new).await?;

    let held: Option<ReputationState> = node.read(&address).await?;
    let held = held.ok_or("Freenet cannot find the reputation box.")?;
    let why = match held.ballots.get(&ballot.voter) {
        Some(there) if there.signature == ballot.signature => None,
        Some(there) if there.credential.since() < ballot.credential.since() => {
            Some("the ballot of an older SkeletonKey counts")
        }
        None if held.ballots.len() >= MAX_BALLOTS => Some("it is full"),
        _ => return Err("another ballot is there".into()),
    };
    // Trying again would change nothing.
    tally.sent.clear();
    tally.judged.clear();
    why.map_or(Ok(()), |why| Err(why.into()))
}

/// On a full ballot, the member with the fewest votes makes room.
fn change_opinions(lines: &mut BTreeMap<Id, Opinion>, judged: &[Judged]) {
    for change in judged {
        let (good, junk) = lines.remove(&change.author).unwrap_or_default();
        let new = (
            good.saturating_add_signed(change.good),
            junk.saturating_add_signed(change.junk),
        );
        if new == (0, 0) {
            continue;
        }
        if lines.len() >= MAX_LINES {
            let votes = |(_, (good, junk)): &(&Id, &Opinion)| *good as u64 + *junk as u64;
            let fewest = lines.iter().min_by_key(votes).map(|(member, _)| *member);
            fewest.and_then(|member| lines.remove(&member));
        }
        lines.insert(change.author, new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> Id {
        Id::new([n; 32])
    }

    fn judged(author: Id, good: i32, junk: i32) -> Judged {
        Judged { author, good, junk }
    }

    #[test]
    fn opinions_follow_the_votes_and_never_fall_below_none() {
        let mut lines = BTreeMap::new();
        change_opinions(&mut lines, &[judged(id(1), 1, 0), judged(id(1), 1, 0)]);
        change_opinions(&mut lines, &[judged(id(1), -1, 1), judged(id(2), 0, 1)]);
        assert_eq!(lines, [(id(1), (1, 1)), (id(2), (0, 1))].into());
        change_opinions(&mut lines, &[judged(id(2), 0, -1), judged(id(1), -5, 0)]);
        assert_eq!(lines, [(id(1), (0, 1))].into());
    }

    #[test]
    fn on_a_full_ballot_the_member_with_the_fewest_votes_makes_room() {
        let full = (0..MAX_LINES as u8).map(|n| (id(n), (3, if n == 7 { 0 } else { 1 })));
        let mut lines: BTreeMap<_, _> = full.collect();
        change_opinions(&mut lines, &[judged(id(3), 1, 0)]);
        assert!(lines.contains_key(&id(7)));
        change_opinions(&mut lines, &[judged(id(200), 1, 0)]);
        assert_eq!((lines.len(), lines.get(&id(7))), (MAX_LINES, None));
        assert_eq!(lines[&id(200)], (1, 0));
    }

    #[test]
    fn a_full_ballot_changes_a_vote_but_takes_no_new_one() {
        let thread = ThreadShardState::default();
        let mut lines: BTreeMap<_, _> = (0..MAX_LINES as u8 - 1).map(|n| (id(n), true)).collect();
        assert_eq!(
            change_vote(&mut lines, &thread, id(150), Some(true)),
            Ok(None)
        );
        let last = change_vote(&mut lines, &thread, id(150), Some(false));
        assert_eq!((last, lines.len()), (Ok(Some(true)), MAX_LINES));
        assert_eq!(
            change_vote(&mut lines, &thread, id(3), None),
            Ok(Some(true))
        );
        assert_eq!(lines.len(), MAX_LINES - 1);
    }

    #[test]
    fn votes_on_posts_that_are_gone_make_room_on_a_full_ballot() {
        use freechan_tools::testing::{first_post, member};
        let post = first_post(&member(1), "here", 1, &["books"]);
        let here = post.post_id();
        let thread = ThreadShardState {
            op: Some(post),
            ..Default::default()
        };
        let gone = (0..MAX_LINES as u8 - 1).map(|n| (id(n), true));
        let mut lines: BTreeMap<_, _> = gone.chain([(here, true)]).collect();
        assert_eq!(lines.len(), MAX_LINES);
        change_vote(&mut lines, &thread, id(200), Some(false)).unwrap();
        assert_eq!(lines, [(here, true), (id(200), false)].into());
    }

    #[test]
    fn a_new_ballot_is_later_than_the_last_whatever_the_clock_says() {
        assert_eq!(after(Some(5), 2, 1), 1000);
        assert_eq!(after(Some(5000), 2, 1), 5001);
        assert_eq!(after(None, 0, 1), 0);
        assert_eq!(after(None, 2, 1), 2);
    }
}
