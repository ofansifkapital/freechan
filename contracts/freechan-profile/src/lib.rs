//! Holds the newest notes of one member, also when the front page has forgotten them.

use freechan_common::{contract_of, v2::*, Admin, Id};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// Of threads, and as many of replies, so that replies never push out a thread.
pub const MAX_NOTES: usize = 1_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProfileParams {
    pub admin_pubkey: Id,
    pub board_tag: String,
    pub member: Id,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ProfileState {
    pub notes: BTreeMap<Id, Note>,
    pub moderation: Moderation,
}

contract_of!(ProfileContract, ProfileState);

impl Contents for ProfileState {
    type Settings = ProfileParams;

    fn from_change(change: DeltaPayload) -> Result<Self, String> {
        let mut s = Self::default();
        match change {
            DeltaPayload::Note(n) => drop(s.notes.insert(n.post_id(), n)),
            DeltaPayload::Tombstone(t) => s.moderation = Moderation::from_hidden(t),
            DeltaPayload::Ban(b) => s.moderation = Moderation::from_ban(b),
            _ => return Err("this change is not for a profile".into()),
        }
        Ok(s)
    }

    fn retain(&mut self, wanted: Wanted) {
        retain(&mut self.notes, wanted);
        self.moderation.retain(wanted);
    }

    fn check(&self, settings: &ProfileParams) -> Result<(), String> {
        let admin = Admin::new(&settings.admin_pubkey);
        for (id, note) in &self.notes {
            filed(note.post_id() == *id && note.head.author == settings.member)?;
            note.verify(&admin)?;
        }
        self.moderation.check(&admin)
    }

    fn add(&mut self, new: Self) {
        for (id, note) in new.notes {
            keep(&mut self.notes, id, note, |_| ());
        }
        self.moderation.add(new.moderation);
    }

    fn settle(&mut self) {
        let known = &self.moderation;
        self.notes.retain(|id, n| {
            !known.is_hidden(id) && (n.is_op() || !known.is_banned(&n.head.issuer, &n.head.author))
        });
        let date = |n: &Note| Reverse(n.head.timestamp);
        keep_first(&mut self.notes, MAX_NOTES, Note::is_op, date);
    }
}
