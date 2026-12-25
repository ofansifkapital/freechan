//! What the admin signs: bans, hidden posts, and closed threads.

use ed25519_dalek::Signature;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Bans a key for good. It names no thread, so it is valid in all of them.
pub struct BanRecord {
    pub author: [u8; 32],
    pub timestamp: i64,
    pub reason: String,
    pub signature: Signature,
}

impl BanRecord {
    pub const DOMAIN: &[u8] = b"freechan:ban:v2:";
    pub const MAX_REASON: usize = 256;

    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(16 + 40 + self.reason.len());
        b.extend_from_slice(Self::DOMAIN);
        b.extend_from_slice(&self.author);
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        b.extend_from_slice(self.reason.as_bytes());
        b
    }

    pub fn verify(&self, admin: &ed25519_dalek::VerifyingKey) -> Result<(), String> {
        if self.reason.len() > Self::MAX_REASON {
            return Err(format!("ban reason exceeds {} bytes", Self::MAX_REASON));
        }
        admin
            .verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid ban signature: {e}"))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Hides a post in its thread.
pub struct TombstoneRecordV2 {
    pub post_id: [u8; 32],
    pub timestamp: i64,
    pub reason: String,
    pub signature: Signature,
}

impl TombstoneRecordV2 {
    pub const DOMAIN: &[u8] = b"freechan:tombstone:v2:";
    pub const MAX_REASON: usize = crate::MAX_TOMBSTONE_REASON;

    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(16 + 44 + self.reason.len());
        b.extend_from_slice(Self::DOMAIN);
        b.extend_from_slice(&self.post_id);
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        b.extend_from_slice(self.reason.as_bytes());
        b
    }

    pub fn verify(&self, admin: &ed25519_dalek::VerifyingKey) -> Result<(), String> {
        if self.reason.len() > Self::MAX_REASON {
            return Err(format!(
                "tombstone reason exceeds {} bytes",
                Self::MAX_REASON
            ));
        }
        admin
            .verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid tombstone signature: {e}"))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Closes a thread. Only the replies in `kept` stay: the date of a reply comes from its
/// author, so nothing else can tell whether it was sent in time.
pub struct CloseRecord {
    pub kept: std::collections::BTreeSet<[u8; 32]>,
    pub timestamp: i64,
    pub signature: Signature,
}

impl CloseRecord {
    pub const DOMAIN: &[u8] = b"freechan:close:v3:";

    pub fn signing_bytes(&self, thread_id: &[u8; 32]) -> Vec<u8> {
        let mut b = Self::DOMAIN.to_vec();
        b.extend_from_slice(thread_id);
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        for id in &self.kept {
            b.extend_from_slice(id);
        }
        b
    }

    pub fn verify(
        &self,
        admin: &ed25519_dalek::VerifyingKey,
        thread_id: &[u8; 32],
    ) -> Result<(), String> {
        admin
            .verify_strict(&self.signing_bytes(thread_id), &self.signature)
            .map_err(|e| format!("invalid close signature: {e}"))
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Hides the notes of a post, on the front page, tag pages and its author's profile.
pub struct TombstoneNotice {
    pub post_id: [u8; 32],
    pub thread_id: [u8; 32],
    pub reason: String,
    pub signature: Signature,
}

impl TombstoneNotice {
    pub const DOMAIN: &[u8] = b"freechan:tombstone-notice:v1:";
    pub const MAX_REASON: usize = crate::MAX_TOMBSTONE_REASON;

    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(16 + 64 + self.reason.len());
        b.extend_from_slice(Self::DOMAIN);
        b.extend_from_slice(&self.post_id);
        b.extend_from_slice(&self.thread_id);
        b.extend_from_slice(self.reason.as_bytes());
        b
    }

    pub fn verify(&self, admin: &ed25519_dalek::VerifyingKey) -> Result<(), String> {
        if self.reason.len() > Self::MAX_REASON {
            return Err(format!(
                "tombstone reason exceeds {} bytes",
                Self::MAX_REASON
            ));
        }
        admin
            .verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid tombstone-notice signature: {e}"))
    }

    pub fn union_into(map: &mut std::collections::BTreeMap<[u8; 32], TombstoneNotice>, t: &Self) {
        crate::v2::keep(map, t.post_id, t.clone(), |_| ());
    }
}

#[cfg(test)]
mod tombstone_notice_tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn key(seed: u64) -> SigningKey {
        let mut b = [0u8; 32];
        b[..8].copy_from_slice(&seed.to_le_bytes());
        SigningKey::from_bytes(&b)
    }

    fn notice(signer: &SigningKey, post: [u8; 32], reason: &str) -> TombstoneNotice {
        let mut t = TombstoneNotice {
            post_id: post,
            thread_id: [7; 32],
            reason: reason.into(),
            signature: ed25519_dalek::Signature::from_bytes(&[0u8; 64]),
        };
        t.signature = signer.sign(&t.signing_bytes());
        t
    }

    #[test]
    fn verify_roundtrip_and_reject() {
        let admin = key(0xAD01);
        let vk = admin.verifying_key();
        let t = notice(&admin, [1; 32], "rule violation");
        assert!(t.verify(&vk).is_ok());
        assert!(t.verify(&key(0x999).verifying_key()).is_err());
        let mut bad = t.clone();
        bad.reason = "different reason".into();
        assert!(bad.verify(&vk).is_err());
        let mut long = t.clone();
        long.reason = "x".repeat(TombstoneNotice::MAX_REASON + 1);
        let err = long.verify(&vk).unwrap_err();
        assert!(err.contains("reason exceeds"));
    }

    #[test]
    fn union_law_is_order_free_and_idempotent() {
        let admin = key(0xAD01);
        let (t1, t2) = (
            notice(&admin, [1; 32], "spam"),
            notice(&admin, [2; 32], "spam"),
        );
        let mut m = std::collections::BTreeMap::new();
        TombstoneNotice::union_into(&mut m, &t1);
        TombstoneNotice::union_into(&mut m, &t2);
        TombstoneNotice::union_into(&mut m, &t1.clone());
        assert_eq!(m.len(), 2);
        let mut alt = std::collections::BTreeMap::new();
        TombstoneNotice::union_into(&mut alt, &t2.clone());
        TombstoneNotice::union_into(&mut alt, &t1.clone());
        assert_eq!(m, alt);
    }

    #[test]
    fn union_law_tiebreak_is_commutative_for_distinct_records() {
        let admin = key(0xAD01);
        let a = notice(&admin, [9; 32], "reason alpha");
        let b = notice(&admin, [9; 32], "reason beta");
        assert_ne!(a, b);
        let mut first = std::collections::BTreeMap::new();
        TombstoneNotice::union_into(&mut first, &a);
        TombstoneNotice::union_into(&mut first, &b);
        let mut second = std::collections::BTreeMap::new();
        TombstoneNotice::union_into(&mut second, &b);
        TombstoneNotice::union_into(&mut second, &a);
        assert_eq!(first, second, "commutative under both orders");
    }
}
