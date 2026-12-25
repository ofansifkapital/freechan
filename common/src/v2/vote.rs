//! Votes. The contracts only store them; clients work out scores.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

pub const VOTE_DOMAIN: &[u8] = b"freechan:vote:v2:";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VoteTarget {
    /// Stored in the thread of the post.
    Post([u8; 32]),
    /// Stored in the profile of the author.
    Author([u8; 32]),
}

impl VoteTarget {
    pub fn tag_byte(&self) -> u8 {
        match self {
            VoteTarget::Post(_) => 0,
            VoteTarget::Author(_) => 1,
        }
    }

    pub fn key(&self) -> &[u8; 32] {
        match self {
            VoteTarget::Post(k) | VoteTarget::Author(k) => k,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct VoteRecord {
    pub voter: [u8; 32],
    pub target: VoteTarget,
    pub approve: bool,
    /// Milliseconds, by the voter's own clock.
    pub ts: i64,
    pub signature: Signature,
    pub credential: crate::SkeletonKeyCredential,
}

impl VoteRecord {
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(80);
        b.extend_from_slice(VOTE_DOMAIN);
        b.extend_from_slice(&self.voter);
        b.push(self.target.tag_byte());
        b.extend_from_slice(self.target.key());
        b.push(self.approve as u8);
        b.extend_from_slice(&self.ts.to_le_bytes());
        b
    }

    pub fn verify(&self, issuer: &crate::Issuer) -> Result<(), String> {
        let vk = VerifyingKey::from_bytes(&self.voter)
            .map_err(|e| format!("bad vote voter key: {e}"))?;
        vk.verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid vote signature: {e}"))?;
        issuer.check(&self.credential, &self.voter)
    }

    /// The newest vote of a member counts, by their own clock.
    pub fn rank(&self) -> (i64, bool) {
        (self.ts, self.approve)
    }
}
