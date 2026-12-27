//! What the admin signs: bans, hidden posts, closed threads, and the tags of the board.

use super::valid_tag;
use crate::{Admin, ByAdmin, Id, Sig};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Why a member was banned or a post hidden, in bytes.
pub const MAX_REASON: usize = 256;

fn check_reason(reason: &str) -> Result<(), String> {
    let short = reason.len() <= MAX_REASON;
    short
        .then_some(())
        .ok_or(format!("a reason has at most {MAX_REASON} bytes"))
}

/// The signature is always a field of this name.
macro_rules! signature {
    () => {
        fn signature(&self) -> &Sig {
            &self.signature
        }

        fn set_signature(&mut self, signature: Sig) {
            self.signature = signature;
        }
    };
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Bans a member for good, or an issuer whose key was stolen. It names no box, so it is valid in
/// all of them.
pub struct BanRecord {
    pub key: Id,
    /// Only for an issuer: the members that they really admitted, who stay.
    pub keep: BTreeSet<Id>,
    pub timestamp: i64,
    pub reason: String,
    pub signature: Sig,
}

impl ByAdmin for BanRecord {
    const NAMESPACE: &'static str = "freechan-ban";

    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = self.key.to_vec();
        b.extend(self.timestamp.to_le_bytes());
        b.extend((self.keep.len() as u32).to_le_bytes());
        b.extend(self.keep.iter().flat_map(|member| **member));
        b.extend(self.reason.as_bytes());
        b
    }

    signature!();
}

impl BanRecord {
    pub fn verify(&self, admin: &Admin) -> Result<(), String> {
        check_reason(&self.reason)?;
        admin.check(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Hides a post, in its thread and wherever a note of it is.
pub struct TombstoneRecordV2 {
    pub post_id: Id,
    pub timestamp: i64,
    pub reason: String,
    pub signature: Sig,
}

impl ByAdmin for TombstoneRecordV2 {
    const NAMESPACE: &'static str = "freechan-hide";

    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = self.post_id.to_vec();
        b.extend(self.timestamp.to_le_bytes());
        b.extend(self.reason.as_bytes());
        b
    }

    signature!();
}

impl TombstoneRecordV2 {
    pub fn verify(&self, admin: &Admin) -> Result<(), String> {
        check_reason(&self.reason)?;
        admin.check(self)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Closes a thread. Only the replies in `kept` stay: the date of a reply comes from its
/// author, so nothing else can tell whether it was sent in time.
pub struct CloseRecord {
    pub thread_id: Id,
    pub kept: BTreeSet<Id>,
    pub timestamp: i64,
    pub signature: Sig,
}

impl ByAdmin for CloseRecord {
    const NAMESPACE: &'static str = "freechan-close";

    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = self.thread_id.to_vec();
        b.extend(self.timestamp.to_le_bytes());
        b.extend(self.kept.iter().flat_map(|reply| **reply));
        b
    }

    signature!();
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Every tag of the board. The newest list counts.
pub struct TagList {
    pub tags: BTreeSet<String>,
    pub timestamp: i64,
    pub signature: Sig,
}

impl ByAdmin for TagList {
    const NAMESPACE: &'static str = "freechan-tags";

    fn signing_bytes(&self) -> Vec<u8> {
        let mut b = self.timestamp.to_le_bytes().to_vec();
        for tag in &self.tags {
            // No tag has a space in it.
            b.extend(tag.as_bytes());
            b.push(b' ');
        }
        b
    }

    signature!();
}

impl TagList {
    pub fn verify(&self, admin: &Admin) -> Result<(), String> {
        if !self.tags.iter().all(|t| valid_tag(t)) {
            return Err("a tag is not allowed".into());
        }
        admin.check(self)
    }
}
