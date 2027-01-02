//! The page of a member. Their box remembers what the front page forgets, and whoever looks brings it
//! what the front page still has.

use crate::{
    list::{date, Author, Line, Row},
    Board, Gathered, Id, ProfileBox,
};
use freechan_common::v2::Note;
use freechan_index::IndexState;
use freechan_profile::ProfileState;
use std::cmp::Reverse;

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// With the name that they chose last.
    pub author: Author,
    /// That they started, the newest first.
    pub threads: Vec<Row>,
    /// The newest first.
    pub replies: Vec<(Id, Line)>,
}

/// The replies on one page that are in the same thread.
#[derive(Clone, Debug, PartialEq)]
pub struct Answers {
    pub thread: Id,
    pub lines: Vec<Line>,
}

/// `None` if the member wrote nothing. `now` is in seconds.
pub fn profile(held: &ProfileState, now: i64) -> Option<Profile> {
    let mut notes: Vec<(Id, &Note)> = held.notes.iter().map(|(id, n)| (*id, n)).collect();
    notes.sort_by_key(|(id, n)| (Reverse(date(n, now)), *id));
    let (_, last) = notes.first()?;
    let author = Author::of(last);
    let (threads, replies): (Vec<_>, Vec<_>) = notes.into_iter().partition(|(_, n)| n.is_op());
    let row = |(id, n)| Row::new(id, n, now);
    let line = |(id, n): (Id, &Note)| (n.thread_id(), Line::new(id, n, now));
    Some(Profile {
        author,
        threads: threads.into_iter().map(row).collect(),
        replies: replies.into_iter().map(line).collect(),
    })
}

impl Answers {
    /// The thread with the newest of these replies comes first.
    pub fn by_thread<'a>(replies: impl IntoIterator<Item = &'a (Id, Line)>) -> Vec<Self> {
        let mut all: Vec<Self> = vec![];
        for (thread, line) in replies {
            let line = line.clone();
            match all.iter_mut().find(|one| one.thread == *thread) {
                Some(one) => one.lines.push(line),
                None => all.push(Self {
                    thread: *thread,
                    lines: vec![line],
                }),
            }
        }
        all
    }
}

impl Gathered<ProfileBox> {
    /// As `whole`, with what the front page has about this member.
    pub fn with_front(
        &self,
        board: &Board,
        front: &IndexState,
    ) -> Option<(ProfileState, Option<ProfileState>)> {
        let member = self.place.0;
        let mut more = ProfileState::default();
        let own = front.notes.iter().filter(|(_, n)| n.head.author == member);
        more.notes.extend(own.map(|(id, n)| (*id, n.clone())));
        // Only those about these posts, or each box would hold all hidden posts of the board.
        let mut hidden = front.moderation.hidden.clone();
        hidden.retain(|post, _| self.held().any(|held| held.notes.contains_key(post)));
        more.moderation.hidden = hidden;
        let more = (more != ProfileState::default()).then_some(more);
        let (whole, missing) = self.whole_with(board, &front.moderation, more)?;
        // A missing box gets something only once, and these notes must not go before the older boxes.
        Some((whole, missing.filter(|_| self.is_complete())))
    }
}
