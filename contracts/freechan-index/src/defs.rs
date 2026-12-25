//! What the front page and tag pages hold, and how two copies merge.

use freechan_common::v2::{PostNotice, PostV2, RegisterThread, TombstoneNotice, MAX_TAG_LEN};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Threads shown on the front page.
pub const WINDOW_SIZE: usize = 500;
/// Threads on a board. When it is full, new ones are refused.
pub const REGISTRY_CAP: usize = 10_000;
pub const TAG_THREADS_CAP: usize = 500;
/// Notes kept for each thread on a tag page.
pub const TAG_NOTICE_WINDOW: usize = 20;
pub const MAX_TITLE_LEN: usize = 128;
pub const MAX_EXCERPT_LEN: usize = 256;
pub const MAX_TAGS: usize = 5;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct IndexParams {
    pub admin_pubkey: [u8; 32],
    pub genesis_issuer_cert: freechan_common::IssuerCert,
    pub board_tag: String,
    #[serde(default)]
    /// `None` for the front page.
    pub tag: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ThreadEntry {
    pub thread_id: [u8; 32],
    pub title: String,
    pub tags: Vec<String>,
    pub excerpt: String,
    /// Address of the image.
    pub thumb: Option<[u8; 32]>,
    /// Hash of the image itself, so that a client can check it.
    pub thumb_hash: Option<[u8; 32]>,
    pub reply_count: u32,
    pub last_activity: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ThreadDescriptor {
    pub thread_id: [u8; 32],
    pub title: String,
    pub tags: Vec<String>,
    pub thumb: Option<[u8; 32]>,
    pub thumb_hash: Option<[u8; 32]>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AddTag {
    pub tag: String,
    pub signature: ed25519_dalek::Signature,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RemoveTag {
    pub tag: String,
    pub signature: ed25519_dalek::Signature,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Bans keys from the front page for good. `epoch` must be higher than the last one.
pub struct BumpBanEpoch {
    pub epoch: u64,
    /// Hash of the ban records in the threads. Not checked here.
    pub ban_digest: [u8; 32],
    #[serde(default)]
    pub add_bans: Vec<[u8; 32]>,
    pub signature: ed25519_dalek::Signature,
}

impl BumpBanEpoch {
    pub const DOMAIN: &[u8] = b"freechan:ban-epoch:v1:";

    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(22 + 40);
        b.extend_from_slice(Self::DOMAIN);
        b.extend_from_slice(&self.epoch.to_le_bytes());
        b.extend_from_slice(&self.ban_digest);
        for a in &self.add_bans {
            b.extend_from_slice(a);
        }
        b
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexState {
    pub tags: Vec<String>,
    pub ban_epoch: u64,
    /// Goes up with every change of the tags. When copies differ, the higher one wins.
    pub tags_version: u64,
    pub threads: BTreeMap<[u8; 32], ThreadEntry>,
    pub notices: BTreeMap<[u8; 32], Vec<PostNotice>>,
    /// Every thread of the board.
    pub registry: Vec<ThreadDescriptor>,
    #[serde(default)]
    pub bans: std::collections::BTreeSet<[u8; 32]>,
    #[serde(default)]
    /// Hidden posts. Their notes stay, and clients leave them out.
    pub tombstoned: BTreeMap<[u8; 32], TombstoneNotice>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct TagState {
    pub threads: BTreeMap<[u8; 32], ThreadDescriptor>,
    pub notices: BTreeMap<[u8; 32], Vec<PostNotice>>,
    #[serde(default)]
    pub tombstoned: BTreeMap<[u8; 32], TombstoneNotice>,
}

pub fn valid_tag(t: &str) -> bool {
    !t.is_empty()
        && t.len() <= MAX_TAG_LEN
        && t.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn tag_body(tag: &str, add: bool) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(if add {
        b"freechan:addtag:v1:"
    } else {
        b"freechan:removetag:v1:"
    });
    b.extend_from_slice(tag.as_bytes());
    b
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum ModeState {
    Index(IndexState),
    Tag(TagState),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum ModeDelta {
    Register(RegisterThread),
    Notice(PostNotice),
    AddTag(AddTag),
    RemoveTag(RemoveTag),
    BumpBanEpoch(BumpBanEpoch),
    TombstoneNotice(TombstoneNotice),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
/// A change. A new thread also brings its signed first post, to prove its author and tags.
pub struct DeltaWrap {
    pub delta: ModeDelta,
    #[serde(default)]
    pub op_post: Option<PostV2>,
}

/// Does not check that the post belongs to `thread_id`, or the author's credential.
fn verify_op_evidence(rt: &RegisterThread, op: &PostV2) -> Result<(), String> {
    op.verify_signature()
        .map_err(|e| format!("OP signature invalid: {e}"))?;
    if op.body.author != rt.author {
        return Err("OP author != registration author".to_string());
    }
    if op.body.tags != rt.tags {
        return Err("registration tags != OP body tag block".to_string());
    }
    Ok(())
}

pub fn apply_wrap(
    st: &mut ModeState,
    params: &IndexParams,
    admin: &ed25519_dalek::VerifyingKey,
    wrap: DeltaWrap,
) -> Result<(), String> {
    match (wrap.delta, wrap.op_post, st) {
        (ModeDelta::Register(rt), Some(op), ModeState::Index(idx)) => {
            verify_op_evidence(&rt, &op)?;
            crate::state::index_register(idx, &rt)
        }
        (ModeDelta::Register(_), None, _) => {
            Err("no OP evidence; re-file with the signed OP".to_string())
        }
        (ModeDelta::Notice(n), _, ModeState::Index(idx)) => crate::state::index_notice(idx, &n),
        (ModeDelta::AddTag(t), _, ModeState::Index(idx)) => {
            crate::state::admin_add_tag(idx, admin, &t)
        }
        (ModeDelta::RemoveTag(t), _, ModeState::Index(idx)) => {
            crate::state::admin_remove_tag(idx, admin, &t)
        }
        (ModeDelta::BumpBanEpoch(b), _, ModeState::Index(idx)) => {
            crate::state::admin_bump_ban_epoch(idx, admin, &b)
        }
        (ModeDelta::TombstoneNotice(t), _, ModeState::Index(idx)) => {
            crate::state::index_tombstone(idx, admin, &t)
        }
        (ModeDelta::Register(rt), Some(op), ModeState::Tag(tag)) => {
            let tag_name = params
                .tag
                .clone()
                .ok_or_else(|| "tag-mode contract missing tag in params".to_string())?;
            verify_op_evidence(&rt, &op)?;
            crate::state::tag_register(tag, &tag_name, &rt)
        }
        (ModeDelta::Notice(n), _, ModeState::Tag(tag)) => crate::state::tag_notice(tag, &n),
        (ModeDelta::TombstoneNotice(t), _, ModeState::Tag(tag)) => {
            crate::state::tag_tombstone(tag, admin, &t)
        }
        (
            ModeDelta::AddTag(_) | ModeDelta::RemoveTag(_) | ModeDelta::BumpBanEpoch(_),
            _,
            ModeState::Tag(_),
        ) => Err("tag registry edits target the index, not a tag shard".to_string()),
    }
}

/// Adds what another copy has and ours lacks. Checks no signatures.
pub fn merge_peer(st: &mut ModeState, peer: ModeState) -> Result<(), String> {
    match (st, peer) {
        (ModeState::Index(mine), ModeState::Index(p)) => {
            for (id, e) in p.threads {
                mine.threads.entry(id).or_insert(e);
            }
            for (id, v) in p.notices {
                let slot = mine.notices.entry(id).or_default();
                for n in v {
                    if !slot.iter().any(|m| m.reply_post_id == n.reply_post_id) {
                        slot.push(n);
                    }
                }
            }
            for d in p.registry {
                if !mine.registry.iter().any(|x| x.thread_id == d.thread_id)
                    && mine.registry.len() < REGISTRY_CAP
                {
                    mine.registry.push(d);
                }
            }
            mine.registry.sort_by_key(|d| d.thread_id);
            if mine.ban_epoch < p.ban_epoch {
                mine.ban_epoch = p.ban_epoch;
            }
            for b in &p.bans {
                mine.bans.insert(*b);
            }
            for t in p.tombstoned.into_values() {
                TombstoneNotice::union_into(&mut mine.tombstoned, &t);
            }
            if mine.tags_version < p.tags_version {
                mine.tags_version = p.tags_version;
                mine.tags = p.tags;
            }
            crate::state::enforce_index_window(mine);
            for (id, entry) in mine.threads.iter_mut() {
                if let Some(v) = mine.notices.get(id) {
                    entry.reply_count = v.len() as u32;
                    entry.last_activity =
                        v.iter().map(|n| n.ts).max().unwrap_or(entry.last_activity);
                }
            }
            Ok(())
        }
        (ModeState::Tag(mine), ModeState::Tag(p)) => {
            for (id, d) in p.threads {
                mine.threads.entry(id).or_insert(d);
            }
            for (id, v) in p.notices {
                let slot = mine.notices.entry(id).or_default();
                for n in v {
                    if !slot.iter().any(|m| m.reply_post_id == n.reply_post_id) {
                        slot.push(n);
                    }
                }
                slot.sort_by_key(|m| std::cmp::Reverse(m.ts));
                slot.truncate(TAG_NOTICE_WINDOW);
            }
            for t in p.tombstoned.into_values() {
                TombstoneNotice::union_into(&mut mine.tombstoned, &t);
            }
            while mine.threads.len() > TAG_THREADS_CAP {
                let victim = *mine.threads.keys().next().expect("len > 0");
                mine.threads.remove(&victim);
                mine.notices.remove(&victim);
            }
            Ok(())
        }
        _ => Err("mode mismatch in peer merge".to_string()),
    }
}
