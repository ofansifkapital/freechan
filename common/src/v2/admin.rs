//! What the admin signs: bans, hidden posts, closed threads, and the tags of the board.

use ed25519_dalek::Signature;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Bans a key for good. It names no box, so it is valid in all of them.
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
/// Hides a post, in its thread and wherever a note of it is.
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
/// Every tag of the board. The newest list counts.
pub struct TagList {
    pub tags: std::collections::BTreeSet<String>,
    pub timestamp: i64,
    pub signature: Signature,
}

impl TagList {
    pub const DOMAIN: &[u8] = b"freechan:tags:v1:";

    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Self::DOMAIN.to_vec();
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        for tag in &self.tags {
            // No tag has a space in it.
            b.extend_from_slice(tag.as_bytes());
            b.push(b' ');
        }
        b
    }

    pub fn verify(&self, admin: &ed25519_dalek::VerifyingKey) -> Result<(), String> {
        if !self.tags.iter().all(|t| super::valid_tag(t)) {
            return Err("a tag is not allowed".into());
        }
        admin
            .verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid signature of the tags: {e}"))
    }
}
