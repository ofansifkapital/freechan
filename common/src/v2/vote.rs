//! Ballots. The contracts only store them; clients work out what they mean.

use super::{keep, keep_first, Moderation};
use crate::{Admin, Credential, Id, Sig};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BTreeMap};

/// In one box.
pub const MAX_BALLOTS: usize = 1_000;
/// On one ballot.
pub const MAX_LINES: usize = 100;

/// What a ballot says about a post or a member.
pub trait Line {
    const NAMESPACE: &'static str;
    fn sign_into(&self, bytes: &mut Vec<u8>);
}

/// A vote on a post: for it, or against it.
impl Line for bool {
    const NAMESPACE: &'static str = "freechan-ballot";

    fn sign_into(&self, bytes: &mut Vec<u8>) {
        bytes.push(*self as u8);
    }
}

/// How many votes for and against all posts of a member.
pub type Opinion = (u32, u32);

impl Line for Opinion {
    const NAMESPACE: &'static str = "freechan-opinions";

    fn sign_into(&self, bytes: &mut Vec<u8>) {
        bytes.extend(self.0.to_le_bytes());
        bytes.extend(self.1.to_le_bytes());
    }
}

/// All that one member says in one box. A new ballot takes the place of the last.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Ballot<L> {
    /// Who admitted the voter.
    pub issuer: Id,
    pub voter: Id,
    pub lines: BTreeMap<Id, L>,
    /// Milliseconds, by the voter's own clock.
    pub ts: i64,
    pub signature: Sig,
    pub credential: Credential,
}

impl<L: Line> Ballot<L> {
    /// What the voter signs, after the board. `thread` is the one that the ballot is for, or
    /// others could put it into another, in the place of the ballot there.
    pub fn signing_bytes(&self, thread: Option<&Id>) -> Vec<u8> {
        let mut b = [&self.issuer[..], &self.voter[..]].concat();
        b.extend(thread.iter().flat_map(|id| &id[..]));
        b.extend(self.ts.to_le_bytes());
        for (about, line) in &self.lines {
            b.extend(&about[..]);
            line.sign_into(&mut b);
        }
        b
    }

    pub fn verify(&self, admin: &Admin, thread: Option<&Id>) -> Result<(), String> {
        if self.lines.len() > MAX_LINES {
            return Err(format!("a ballot has at most {MAX_LINES} lines"));
        }
        let by = (&self.issuer, &self.voter);
        let (body, signature) = (self.signing_bytes(thread), &self.signature);
        admin.check_member(L::NAMESPACE, by, &body, signature, &self.credential)
    }
}

/// By voter.
pub type Ballots<L> = BTreeMap<Id, Ballot<L>>;

impl Moderation {
    /// Adds ballots that passed `verify`. Those that are banned go first: a member can have two
    /// issuers, and a ballot through the banned one must not take the place of the other.
    pub fn add_ballots<L>(&self, held: &mut Ballots<L>, mut new: Ballots<L>)
    where
        Ballot<L>: Serialize + PartialEq,
    {
        for ballots in [&mut *held, &mut new] {
            ballots.retain(|_, b| !self.is_banned(&b.issuer, &b.voter));
        }
        for (voter, ballot) in new {
            // The older certificate first, or a newer one could lose the place in a full box.
            let rank = |b: &Ballot<L>| (Reverse(b.credential.since()), b.ts);
            keep(held, voter, ballot, rank);
        }
    }

    /// Of too many, those of the members who joined first stay: nobody can lie about that. A ballot
    /// without lines stays too, or an old copy would bring back the votes that it took back.
    pub fn settle_ballots<L>(&self, held: &mut Ballots<L>) {
        held.retain(|_, b| !self.is_banned(&b.issuer, &b.voter));
        keep_first(held, MAX_BALLOTS, |_| (), |b| b.credential.since());
    }
}
