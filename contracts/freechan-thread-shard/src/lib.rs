//! Holds one thread: its first post, replies, ballots, the posts of other threads that quote it,
//! bans, hidden posts, and whether it is closed.

use freechan_common::{contract_of, v2::*, Admin, Id};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Posts in a thread, the first included.
pub const MAX_POSTS: usize = 500;
/// Limits how many replies of others one member can push out with false dates.
pub const MAX_REPLIES_PER_AUTHOR: usize = 100;
/// Limits how much one member can add to a thread through quotes.
pub const MAX_QUOTES_PER_AUTHOR: usize = 32;
/// Of all members.
pub const MAX_QUOTES: usize = 1_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ThreadShardParams {
    pub admin_pubkey: Id,
    /// The ID of the first post, which fixes that post for good.
    pub thread_id: Id,
    pub board_tag: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ThreadShardState {
    /// Stays even when its author is banned, because the thread hangs on it.
    pub op: Option<PostV2>,
    pub replies: BTreeMap<Id, PostV2>,
    /// Posts in other threads that quote a post here.
    pub quotes: BTreeMap<Id, Note>,
    /// Hidden posts stay, and clients do not show them.
    pub moderation: Moderation,
    /// A line can be about a post that is not here, or by the voter. Clients skip those.
    #[serde(default)]
    pub ballots: Ballots<bool>,
    pub closed: Option<CloseRecord>,
}

contract_of!(ThreadShard, ThreadShardState);

impl Contents for ThreadShardState {
    type Settings = ThreadShardParams;

    fn from_change(change: DeltaPayload) -> Result<Self, String> {
        let mut s = Self::default();
        match change {
            DeltaPayload::Post(p) if p.is_op() => s.op = Some(p),
            DeltaPayload::Post(p) => drop(s.replies.insert(p.post_id(), p)),
            DeltaPayload::Note(n) => drop(s.quotes.insert(n.post_id(), n)),
            DeltaPayload::Tombstone(t) => s.moderation = Moderation::from_hidden(t),
            DeltaPayload::Ban(b) => s.moderation = Moderation::from_ban(b),
            DeltaPayload::CloseThread(c) => s.closed = Some(c),
            DeltaPayload::Ballot(b) => drop(s.ballots.insert(b.voter, b)),
            _ => return Err("this change is not for a thread".into()),
        }
        Ok(s)
    }

    fn retain(&mut self, wanted: Wanted) {
        retain_one(&mut self.op, wanted);
        retain_one(&mut self.closed, wanted);
        retain(&mut self.replies, wanted);
        retain(&mut self.quotes, wanted);
        retain(&mut self.ballots, wanted);
        self.moderation.retain(wanted);
    }

    fn check(&self, settings: &ThreadShardParams) -> Result<(), String> {
        let admin = Admin::new(&settings.admin_pubkey);
        let here = settings.thread_id;
        if let Some(op) = &self.op {
            filed(op.is_op() && op.post_id() == here)?;
            op.verify(&admin)?;
        }
        for (id, reply) in &self.replies {
            filed(reply.body.thread_id == Some(here) && reply.post_id() == *id)?;
            reply.verify(&admin)?;
        }
        for (id, note) in &self.quotes {
            // For its own posts, the thread knows better.
            filed(note.post_id() == *id && note.thread_id() != here)?;
            note.verify(&admin)?;
        }
        for (voter, ballot) in &self.ballots {
            filed(ballot.voter == *voter)?;
            ballot.verify(&admin, Some(&here))?;
        }
        if let Some(c) = &self.closed {
            filed(c.thread_id == here)?;
            admin.check(c)?;
        }
        self.moderation.check(&admin)
    }

    fn add(&mut self, new: Self) {
        replace(&mut self.op, new.op, |_| ());
        replace(&mut self.closed, new.closed, |c| c.timestamp);
        for (id, post) in new.replies {
            keep(&mut self.replies, id, post, |_| ());
        }
        for (id, note) in new.quotes {
            keep(&mut self.quotes, id, note, |_| ());
        }
        self.moderation.add(new.moderation);
        self.moderation.add_ballots(&mut self.ballots, new.ballots);
    }

    fn settle(&mut self, _: &Self::Settings) {
        let known = &self.moderation;
        self.replies
            .retain(|_, p| !known.is_banned(&p.body.issuer, &p.body.author));
        self.quotes.retain(|id, n| {
            !known.is_banned(&n.head.issuer, &n.head.author) && !known.is_hidden(id)
        });
        known.settle_ballots(&mut self.ballots);
        if let Some(c) = &self.closed {
            self.replies.retain(|id, _| c.kept.contains(id));
        }
        let (author, date) = (|p: &PostV2| p.body.author, |p: &PostV2| p.body.timestamp);
        keep_first(&mut self.replies, MAX_REPLIES_PER_AUTHOR, author, date);
        keep_first(&mut self.replies, MAX_POSTS - 1, |_| (), date);

        let (op, replies) = (self.op.as_ref().map(PostV2::post_id), &self.replies);
        let here = |post: &Id| op == Some(*post) || replies.contains_key(post);
        self.quotes
            .retain(|_, n| n.head.post_refs.iter().any(|r| here(&r.post_id)));
        let (author, date) = (|n: &Note| n.head.author, |n: &Note| n.head.timestamp);
        keep_first(&mut self.quotes, MAX_QUOTES_PER_AUTHOR, author, date);
        keep_first(&mut self.quotes, MAX_QUOTES, |_| (), date);
    }
}
