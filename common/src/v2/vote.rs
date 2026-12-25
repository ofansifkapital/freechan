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

    pub fn verify(&self) -> Result<(), String> {
        let vk = VerifyingKey::from_bytes(&self.voter)
            .map_err(|e| format!("bad vote voter key: {e}"))?;
        vk.verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid vote signature: {e}"))
    }

    pub fn dedup_key(&self) -> ([u8; 32], VoteTarget) {
        (self.voter, self.target)
    }
}

pub fn vote_record_wins<'a>(a: &'a VoteRecord, b: &'a VoteRecord) -> &'a VoteRecord {
    if a.ts > b.ts || (a.ts == b.ts && a.approve && !b.approve) {
        a
    } else {
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::Signer;

    fn signed(
        voter: &ed25519_dalek::SigningKey,
        target: VoteTarget,
        approve: bool,
        ts: i64,
    ) -> VoteRecord {
        let mut r = VoteRecord {
            voter: voter.verifying_key().to_bytes(),
            target,
            approve,
            ts,
            signature: Signature::from_bytes(&[0u8; 64]),
            credential: crate::SkeletonKeyCredential {
                body: String::new(),
                signature_b64: String::new(),
            },
        };
        r.signature = voter.sign(&r.signing_bytes());
        r
    }

    #[test]
    fn sign_verify_roundtrip() {
        let sk = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let v = signed(&sk, VoteTarget::Post([1u8; 32]), true, 1_700_000_000);
        assert!(v.verify().is_ok());
    }

    #[test]
    fn tampered_byte_rejected() {
        let sk = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let mut v = signed(&sk, VoteTarget::Author([2u8; 32]), false, 1_700_000_000);
        v.approve = !v.approve;
        assert!(v.verify().is_err());
    }

    #[test]
    fn highest_ts_wins() {
        let sk = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let a = signed(&sk, VoteTarget::Post([1u8; 32]), true, 100);
        let b = signed(&sk, VoteTarget::Post([1u8; 32]), false, 200);
        assert_eq!(vote_record_wins(&a, &b).ts, 200);
        assert_eq!(vote_record_wins(&b, &a).ts, 200);
    }
}
