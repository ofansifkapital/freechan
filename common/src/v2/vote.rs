//! Votes. The contracts only store them; clients work out scores.

use crate::{Admin, Credential, Id, Sig};
use serde::{Deserialize, Serialize};

pub const VOTE_NAMESPACE: &str = "freechan-vote";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VoteTarget {
    /// Stored in the thread of the post.
    Post(Id),
    /// Stored in the profile of the author.
    Author(Id),
}

impl VoteTarget {
    pub fn tag_byte(&self) -> u8 {
        match self {
            VoteTarget::Post(_) => 0,
            VoteTarget::Author(_) => 1,
        }
    }

    pub fn key(&self) -> &Id {
        match self {
            VoteTarget::Post(k) | VoteTarget::Author(k) => k,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct VoteRecord {
    /// Who admitted the voter.
    pub issuer: Id,
    pub voter: Id,
    pub target: VoteTarget,
    pub approve: bool,
    /// Milliseconds, by the voter's own clock.
    pub ts: i64,
    pub signature: Sig,
    pub credential: Credential,
}

impl VoteRecord {
    /// What the voter signs, after the board.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = [&self.issuer[..], &self.voter[..]].concat();
        b.push(self.target.tag_byte());
        b.extend(&self.target.key()[..]);
        b.push(self.approve as u8);
        b.extend(self.ts.to_le_bytes());
        b
    }

    pub fn verify(&self, admin: &Admin) -> Result<(), String> {
        let by = (&self.issuer, &self.voter);
        let (body, signature) = (self.signing_bytes(), &self.signature);
        admin.check_member(VOTE_NAMESPACE, by, &body, signature, &self.credential)
    }

    /// The newest vote of a member counts, by their own clock.
    pub fn rank(&self) -> (i64, bool) {
        (self.ts, self.approve)
    }
}
