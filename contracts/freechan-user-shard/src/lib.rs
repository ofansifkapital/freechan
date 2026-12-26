//! Holds one member's profile: notes of their own posts, and votes about them.

use freechan_common::{authorities, contract_of, v2::*, IssuerCert};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeMap;

type Id = [u8; 32];

/// Threads and replies are counted apart.
pub const MAX_NOTES: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct UserShardParams {
    pub admin_pubkey: [u8; 32],
    pub genesis_issuer_cert: IssuerCert,
    pub board_tag: String,
    /// The member this profile is about.
    pub member: Id,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct UserShardState {
    pub notes: BTreeMap<Id, Note>,
    /// By voter.
    pub votes: BTreeMap<Id, VoteRecord>,
    pub moderation: Moderation,
}

contract_of!(UserShardContract, UserShardState);

impl Contents for UserShardState {
    type Settings = UserShardParams;

    fn from_change(change: DeltaPayload) -> Result<Self, String> {
        let mut s = Self::default();
        match change {
            DeltaPayload::Note(n) => drop(s.notes.insert(n.post_id(), n)),
            DeltaPayload::Vote(v) => drop(s.votes.insert(v.voter, v)),
            DeltaPayload::Tombstone(t) => s.moderation = Moderation::from_hidden(t),
            DeltaPayload::Ban(b) => s.moderation = Moderation::from_ban(b),
            _ => return Err("this change is not for a profile".into()),
        }
        Ok(s)
    }

    fn retain(&mut self, wanted: Wanted) {
        retain(&mut self.notes, wanted);
        retain(&mut self.votes, wanted);
        self.moderation.retain(wanted);
    }

    fn check(&self, settings: &UserShardParams) -> Result<(), String> {
        let (admin, issuer) = authorities(&settings.admin_pubkey, &settings.genesis_issuer_cert)?;
        for (id, note) in &self.notes {
            filed(note.post_id() == *id && note.head.author == settings.member)?;
            note.verify(&issuer)?;
        }
        for (voter, v) in &self.votes {
            filed(v.voter == *voter && v.target == VoteTarget::Author(settings.member))?;
            v.verify(&issuer)?;
        }
        self.moderation.check(&admin)
    }

    fn add(&mut self, new: Self) {
        for (id, note) in new.notes {
            keep(&mut self.notes, id, note, |_| ());
        }
        for (voter, v) in new.votes {
            keep(&mut self.votes, voter, v, VoteRecord::rank);
        }
        self.moderation.add(new.moderation);
    }

    fn settle(&mut self, _: &Self::Settings) {
        let known = &self.moderation;
        self.notes.retain(|id, n| {
            !known.is_hidden(id) && (n.is_op() || !known.is_banned(&n.head.author))
        });
        self.votes.retain(|_, v| !known.is_banned(&v.voter));
        let date = |n: &Note| Reverse(n.head.timestamp);
        keep_first(&mut self.notes, MAX_NOTES, Note::is_op, date);
    }
}
