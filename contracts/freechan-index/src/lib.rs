//! The front page of a board, the page of one tag, or a page of the archive. The settings say
//! which.
//!
//! It holds the newest notes, and the note of the first post of each thread that they are in.
//! The archive has a page for each period, with the first posts from that period, and a few
//! replies to each.

use freechan_common::{authorities, contract_of, v2::*, IssuerCert};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

type Id = [u8; 32];

/// With the first posts that stay for their replies, a page can hold twice as many. More would
/// be too slow to check: Freenet stops a contract after five seconds.
pub const MAX_NOTES: usize = 2_000;
/// Limits how many notes of others one member can push out.
pub const MAX_NOTES_PER_MEMBER: usize = 200;
/// With their replies, as many notes as another page can hold.
pub const THREADS_IN_ARCHIVE: usize = 1_000;
pub const THREADS_IN_ARCHIVE_PER_MEMBER: usize = 100;
/// They show that others took part, so that the thread stays when its author is banned.
pub const REPLIES_IN_ARCHIVE: usize = 3;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct IndexParams {
    pub admin_pubkey: [u8; 32],
    pub genesis_issuer_cert: IssuerCert,
    pub board_tag: String,
    pub page: Page,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Front,
    Tag(String),
    /// Threads started at or after the first time and before the second, in seconds.
    Archive(i64, i64),
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct IndexState {
    pub notes: BTreeMap<Id, Note>,
    pub moderation: Moderation,
    /// Only on the front page.
    pub tags: Option<TagList>,
}

contract_of!(IndexContract, IndexState);

impl Contents for IndexState {
    type Settings = IndexParams;

    fn from_change(change: DeltaPayload) -> Result<Self, String> {
        let mut s = Self::default();
        match change {
            DeltaPayload::Note(n) => drop(s.notes.insert(n.post_id(), n)),
            DeltaPayload::Tombstone(t) => s.moderation = Moderation::from_hidden(t),
            DeltaPayload::Ban(b) => s.moderation = Moderation::from_ban(b),
            DeltaPayload::Tags(t) => s.tags = Some(t),
            _ => return Err("this change is not for a front page".into()),
        }
        Ok(s)
    }

    fn retain(&mut self, wanted: Wanted) {
        retain(&mut self.notes, wanted);
        self.moderation.retain(wanted);
        retain_one(&mut self.tags, wanted);
    }

    fn check(&self, settings: &IndexParams) -> Result<(), String> {
        let (admin, issuer) = authorities(&settings.admin_pubkey, &settings.genesis_issuer_cert)?;
        for (id, note) in &self.notes {
            filed(note.post_id() == *id)?;
            filed(match &settings.page {
                Page::Front => true,
                Page::Tag(tag) => !note.is_op() || note.head.tags.contains(tag),
                Page::Archive(from, until) => {
                    !note.is_op() || (*from..*until).contains(&note.head.timestamp)
                }
            })?;
            note.verify(&issuer)?;
        }
        if let Some(tags) = &self.tags {
            filed(settings.page == Page::Front)?;
            tags.verify(&admin)?;
        }
        self.moderation.check(&admin)
    }

    fn add(&mut self, new: Self) {
        for (id, note) in new.notes {
            keep(&mut self.notes, id, note, |_| ());
        }
        self.moderation.add(new.moderation);
        replace(&mut self.tags, new.tags, |t| t.timestamp);
    }

    fn settle(&mut self, settings: &IndexParams) {
        let known = &self.moderation;
        self.notes.retain(|id, _| !known.is_hidden(id));
        let first = |(id, n): (&Id, &Note)| n.is_op().then_some(*id);
        let threads: BTreeSet<Id> = self.notes.iter().filter_map(first).collect();
        self.notes
            .retain(|_, n| n.head.thread_id.is_none_or(|t| threads.contains(&t)));

        if let Page::Archive(..) = settings.page {
            return self.settle_archive();
        }
        // A thread of a banned member stays only as long as others have replies in it.
        let counted = |n: &&Note| !known.is_banned(&n.head.author);
        let mut newest: BTreeMap<Id, &Note> = self.notes.iter().map(|(id, n)| (*id, n)).collect();
        newest.retain(|_, n| counted(n));
        let date = |n: &&Note| Reverse(n.head.timestamp);
        keep_first(&mut newest, MAX_NOTES_PER_MEMBER, |n| n.head.author, date);
        keep_first(&mut newest, MAX_NOTES, |_| (), date);
        let mut stay: BTreeSet<Id> = newest.values().filter_map(|n| n.head.thread_id).collect();
        stay.extend(newest.keys());
        self.notes.retain(|id, _| stay.contains(id));
    }
}

impl IndexState {
    fn settle_archive(&mut self) {
        let known = &self.moderation;
        let (mut threads, mut replies): (BTreeMap<Id, Note>, BTreeMap<Id, Note>) =
            std::mem::take(&mut self.notes)
                .into_iter()
                .partition(|(_, n)| n.is_op());
        let author = |n: &Note| threads[&n.thread_id()].head.author;
        replies.retain(|_, n| n.head.author != author(n) && !known.is_banned(&n.head.author));
        let date = |n: &Note| n.head.timestamp;
        let member = |n: &Note| (n.head.thread_id, n.head.author);
        keep_first(&mut replies, 1, member, date);
        keep_first(&mut replies, REPLIES_IN_ARCHIVE, |n| n.head.thread_id, date);

        let answered: BTreeSet<Id> = replies.values().map(Note::thread_id).collect();
        threads.retain(|id, n| !known.is_banned(&n.head.author) || answered.contains(id));
        let newest = |n: &Note| Reverse(n.head.timestamp);
        let limit = THREADS_IN_ARCHIVE_PER_MEMBER;
        keep_first(&mut threads, limit, |n| n.head.author, newest);
        keep_first(&mut threads, THREADS_IN_ARCHIVE, |_| (), newest);
        replies.retain(|_, n| threads.contains_key(&n.thread_id()));
        self.notes = threads;
        self.notes.append(&mut replies);
    }
}
