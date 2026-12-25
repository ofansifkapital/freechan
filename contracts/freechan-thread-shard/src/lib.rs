//! Holds one thread: its first post, replies, votes, quotes from other threads,
//! bans, hidden posts, and whether it is closed.
//!
//! A single change and a whole copy take the same three steps. `check` looks at each record
//! by itself. `add` puts the records together by a fixed rule. `settle` then removes what the
//! bans, the closing and the limits do not allow. So copies agree once they have met, and one
//! unwanted record never keeps the others out.

use ed25519_dalek::VerifyingKey;
use freechan_common::v2::{
    digest, keep, pack, replaces, thread_id_from_op, BanRecord, CloseRecord, DeltaEnvelope,
    DeltaPayload, PostV2, QuoteAttestation, TombstoneRecordV2, VoteRecord, VoteTarget,
    ENVELOPE_VERSION,
};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type Id = [u8; 32];

/// Posts in a thread, the first included.
pub const MAX_POSTS: usize = 500;
/// Limits how many replies of others one member can push out with false dates.
pub const MAX_REPLIES_PER_AUTHOR: usize = 100;
/// Limits how much one member can add to a thread through quotes.
pub const MAX_QUOTES_PER_AUTHOR: usize = 32;

pub struct ThreadShard;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ThreadShardParams {
    pub admin_pubkey: [u8; 32],
    pub genesis_issuer_cert: freechan_common::IssuerCert,
    /// The ID of the first post, which fixes that post for good.
    pub thread_id: Id,
    pub board_tag: String,
    #[serde(default)]
    /// Address of the names contract. Without it, names are not checked and votes are refused.
    pub name_registry: Option<[u8; 32]>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ThreadShardState {
    #[serde(default)]
    /// Stays even when its author is banned, because the thread hangs on it.
    pub op: Option<PostV2>,
    #[serde(default)]
    pub replies: BTreeMap<Id, PostV2>,
    #[serde(default)]
    /// By quoted post, quoting post, and author of the quoting post.
    pub quotes: BTreeMap<(Id, Id, [u8; 32]), QuoteAttestation>,
    #[serde(default)]
    pub bans: BTreeMap<[u8; 32], BanRecord>,
    #[serde(default)]
    pub tombstones: BTreeMap<Id, TombstoneRecordV2>,
    #[serde(default)]
    /// By voter and post.
    pub votes: BTreeMap<([u8; 32], Id), VoteRecord>,
    #[serde(default)]
    pub closed: Option<CloseRecord>,
}

impl ThreadShardState {
    /// A single change, as contents that hold nothing else.
    fn from_payload(payload: DeltaPayload) -> Result<Self, String> {
        let mut s = Self::default();
        match payload {
            DeltaPayload::Post(p) if p.is_op() => s.op = Some(p),
            DeltaPayload::Post(p) => drop(s.replies.insert(p.post_id(), p)),
            DeltaPayload::QuoteAttestation(q) => {
                let key = (q.target_post_id, q.source_post_id, q.author);
                s.quotes.insert(key, q);
            }
            DeltaPayload::Tombstone(t) => drop(s.tombstones.insert(t.post_id, t)),
            DeltaPayload::Ban(b) => drop(s.bans.insert(b.author, b)),
            DeltaPayload::CloseThread(c) => s.closed = Some(c),
            DeltaPayload::Vote(v) => drop(s.votes.insert((v.voter, *v.target.key()), v)),
            DeltaPayload::RegisterThread(_) | DeltaPayload::PostNotice(_) => {
                return Err("this change is not for a thread".into())
            }
        }
        Ok(s)
    }

    fn posts(&self) -> impl Iterator<Item = &PostV2> {
        self.op.iter().chain(self.replies.values())
    }

    /// Leaves only what `known` does not hold already.
    fn forget(&mut self, known: &Self) {
        fn news<K: Ord, R: PartialEq>(map: &mut BTreeMap<K, R>, known: &BTreeMap<K, R>) {
            map.retain(|key, record| known.get(key) != Some(record));
        }
        self.op.take_if(|p| known.op.as_ref() == Some(p));
        self.closed.take_if(|c| known.closed.as_ref() == Some(c));
        news(&mut self.replies, &known.replies);
        news(&mut self.quotes, &known.quotes);
        news(&mut self.bans, &known.bans);
        news(&mut self.tombstones, &known.tombstones);
        news(&mut self.votes, &known.votes);
    }

    /// Checks that each record is genuine and filed in its own place.
    fn check(&self, params: &ThreadShardParams) -> Result<(), String> {
        let admin = VerifyingKey::from_bytes(&params.admin_pubkey)
            .map_err(|e| format!("bad admin key: {e}"))?;
        let issuer = params.genesis_issuer_cert.verify(&admin)?;
        let filed = |right: bool| {
            right
                .then_some(())
                .ok_or("a record is filed in the wrong place")
        };

        if let Some(op) = &self.op {
            filed(op.is_op() && thread_id_from_op(&op.body) == params.thread_id)?;
        }
        for (id, reply) in &self.replies {
            filed(reply.body.thread_id == Some(params.thread_id) && reply.post_id() == *id)?;
        }
        for post in self.posts() {
            post.verify_signature()?;
            post.body.validate_structure()?;
            post.credential.verify(&issuer, &post.body.author)?;
        }
        for (key, q) in &self.quotes {
            filed(*key == (q.target_post_id, q.source_post_id, q.author))?;
            q.verify()?;
            q.credential.verify(&issuer, &q.author)?;
        }
        for ((voter, post), v) in &self.votes {
            filed(v.voter == *voter && v.target == VoteTarget::Post(*post))?;
            v.verify()?;
            v.credential.verify(&issuer, voter)?;
        }
        for (id, t) in &self.tombstones {
            filed(t.post_id == *id)?;
            t.verify(&admin)?;
        }
        for (author, b) in &self.bans {
            filed(b.author == *author)?;
            b.verify(&admin)?;
        }
        if let Some(c) = &self.closed {
            c.verify(&admin, &params.thread_id)?;
        }
        Ok(())
    }

    /// Adds records that passed `check`.
    fn add(&mut self, new: Self) {
        if let Some(op) = new.op {
            if self
                .op
                .as_ref()
                .is_none_or(|old| replaces(&op, old, |_| ()))
            {
                self.op = Some(op);
            }
        }
        if let Some(c) = new.closed {
            if self
                .closed
                .as_ref()
                .is_none_or(|old| replaces(&c, old, |c| c.timestamp))
            {
                self.closed = Some(c);
            }
        }
        for (id, post) in new.replies {
            keep(&mut self.replies, id, post, |_| ());
        }
        for (key, q) in new.quotes {
            // The oldest, because `settle` keeps the oldest too.
            keep(&mut self.quotes, key, q, |q| std::cmp::Reverse(q.timestamp));
        }
        for (author, b) in new.bans {
            keep(&mut self.bans, author, b, |b| b.timestamp);
        }
        for (id, t) in new.tombstones {
            keep(&mut self.tombstones, id, t, |t| t.timestamp);
        }
        for (key, v) in new.votes {
            keep(&mut self.votes, key, v, VoteRecord::rank);
        }
    }

    /// Removes what the bans, the closing and the limits do not allow. It never looks at the
    /// date of a ban, because the date of a post comes from its author, who can lie.
    fn settle(&mut self) {
        let bans = &self.bans;
        self.replies
            .retain(|_, p| !bans.contains_key(&p.body.author));
        self.quotes.retain(|_, q| !bans.contains_key(&q.author));
        self.votes.retain(|_, v| !bans.contains_key(&v.voter));
        if let Some(c) = &self.closed {
            self.replies.retain(|id, _| c.kept.contains(id));
        }
        let replies = self.replies.iter();
        for id in over_limit(
            replies
                .map(|(id, p)| (p.body.author, p.body.timestamp, *id))
                .collect(),
            MAX_REPLIES_PER_AUTHOR,
        ) {
            self.replies.remove(&id);
        }
        let replies = self.replies.iter();
        for id in over_limit(
            replies.map(|(id, p)| ((), p.body.timestamp, *id)).collect(),
            MAX_POSTS - 1,
        ) {
            self.replies.remove(&id);
        }
        let (op, replies) = (self.op.as_ref().map(PostV2::post_id), &self.replies);
        let here = |post: &Id| op == Some(*post) || replies.contains_key(post);
        self.votes.retain(|(_, post), _| here(post));
        self.quotes.retain(|(post, _, _), _| here(post));
        let quotes = self.quotes.iter();
        for key in over_limit(
            quotes
                .map(|(key, q)| (q.author, q.timestamp, *key))
                .collect(),
            MAX_QUOTES_PER_AUTHOR,
        ) {
            self.quotes.remove(&key);
        }
    }
}

/// Keeps the oldest records of each group, and returns the keys of the others.
fn over_limit<G: Ord + Copy, K: Ord>(mut records: Vec<(G, i64, K)>, limit: usize) -> Vec<K> {
    records.sort();
    let (mut group, mut seen) = (None, 0);
    records.retain(|(g, _, _)| {
        seen = if group == Some(*g) { seen + 1 } else { 1 };
        group = Some(*g);
        seen > limit
    });
    records.into_iter().map(|(_, _, key)| key).collect()
}

#[derive(Serialize, Deserialize, Clone, Debug)]
/// The contents of the names contract. Copied here because two contracts cannot be
/// linked into one program.
pub struct NameRegistryMirror {
    pub claims: std::collections::BTreeMap<[u8; 32], NameClaimMirror>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NameClaimMirror {
    pub author: [u8; 32],
    pub name: String,
    pub ts: i64,
    pub signature: ed25519_dalek::Signature,
}

fn verify_registry_state(reg: &NameRegistryMirror) -> Result<(), String> {
    for (vk, claim) in &reg.claims {
        if vk != &claim.author {
            return Err("registry key != claim author".to_string());
        }
        let mut body = Vec::new();
        body.extend_from_slice(b"freechan:claimname:v1:");
        body.extend_from_slice(&claim.author);
        body.extend_from_slice(claim.name.as_bytes());
        body.extend_from_slice(&claim.ts.to_le_bytes());
        let vk_k = VerifyingKey::from_bytes(vk).map_err(|_| "bad registry key".to_string())?;
        vk_k.verify_strict(&body, &claim.signature)
            .map_err(|e| format!("registry claim signature invalid: {e}"))?;
    }
    Ok(())
}

/// Names whose signatures were all checked. The only way to make one is `verify`.
struct VerifiedRegistry<'a>(&'a NameRegistryMirror);

impl<'a> VerifiedRegistry<'a> {
    fn verify(reg: &'a NameRegistryMirror) -> Result<Self, String> {
        verify_registry_state(reg).map_err(|e| format!("registry state invalid: {e}"))?;
        Ok(VerifiedRegistry(reg))
    }

    fn claim_for(&self, author: &[u8; 32]) -> Option<&NameClaimMirror> {
        self.0.claims.get(author)
    }
}

/// Only a key with a claimed name may vote, and a post may carry only a claimed name.
/// Returns false if Freenet must fetch the names first.
fn check_names(
    new: &ThreadShardState,
    params: &ThreadShardParams,
    names: Option<&VerifiedRegistry>,
) -> Result<bool, String> {
    if params.name_registry.is_none() {
        return match new.votes.is_empty() {
            true => Ok(true),
            false => Err("votes need the address of the names contract".into()),
        };
    }
    let named = || new.posts().filter(|p| p.body.author_name.is_some());
    if new.votes.is_empty() && named().next().is_none() {
        return Ok(true);
    }
    let Some(names) = names else {
        return Ok(false);
    };
    for (voter, _) in new.votes.keys() {
        if names.claim_for(voter).is_none() {
            return Err("vote rejected: voter has no claimed name".into());
        }
    }
    for p in named() {
        let claimed = names.claim_for(&p.body.author).map(|c| &c.name);
        if claimed != p.body.author_name.as_ref() {
            return Err("the author did not claim the name on this post".into());
        }
    }
    Ok(true)
}

fn invalid(msg: String) -> ContractError {
    ContractError::Other(format!("thread-shard: {msg}"))
}

fn read<T: serde::de::DeserializeOwned>(what: &str, bytes: &[u8]) -> Result<T, ContractError> {
    ciborium::de::from_reader(bytes).map_err(|e| invalid(format!("{what} CBOR: {e}")))
}

/// Freenet passes the empty contents of a new box through every function.
fn read_state(bytes: &[u8]) -> Result<ThreadShardState, ContractError> {
    if bytes.is_empty() {
        return Ok(ThreadShardState::default());
    }
    read("state", bytes)
}

#[contract]
impl ContractInterface for ThreadShard {
    fn validate_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        _related: RelatedContracts<'static>,
    ) -> Result<ValidateResult, ContractError> {
        let params: ThreadShardParams = read("params", parameters.as_ref())?;
        let shard = read_state(state.as_ref())?;
        shard.check(&params).map_err(invalid)?;
        let mut settled = shard.clone();
        settled.settle();
        if settled != shard {
            return Err(invalid("holds records that are not allowed".into()));
        }
        // Reading skips what it does not know, so it could hide megabytes of rubbish.
        if !state.as_ref().is_empty() && pack(&shard) != state.as_ref() {
            return Err(invalid("holds more than its records".into()));
        }
        Ok(ValidateResult::Valid)
    }

    fn update_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        data: Vec<UpdateData<'static>>,
    ) -> Result<UpdateModification<'static>, ContractError> {
        let params: ThreadShardParams = read("params", parameters.as_ref())?;
        let mut shard = read_state(state.as_ref())?;

        // Freenet sends the whole batch again with the names added.
        let mut mirror: Option<NameRegistryMirror> = None;
        let mut incoming = Vec::new();
        for update in &data {
            let bytes = match update {
                UpdateData::Delta(d) => d.as_ref(),
                UpdateData::State(s) => s.as_ref(),
                UpdateData::RelatedState { related_to, state }
                    if Some(related_to.as_bytes())
                        == params.name_registry.as_ref().map(|b| &b[..]) =>
                {
                    mirror = Some(read("registry", state.as_ref())?);
                    continue;
                }
                other => return Err(invalid(format!("unsupported update: {other:?}"))),
            };
            incoming.push(if bytes.first() == Some(&ENVELOPE_VERSION) {
                let envelope = DeltaEnvelope::decode(bytes).map_err(invalid)?;
                ThreadShardState::from_payload(envelope.payload).map_err(invalid)?
            } else {
                read_state(bytes)?
            });
        }
        let names = mirror
            .as_ref()
            .map(VerifiedRegistry::verify)
            .transpose()
            .map_err(invalid)?;

        for mut new in incoming {
            new.forget(&shard);
            new.check(&params).map_err(invalid)?;
            if !check_names(&new, &params, names.as_ref()).map_err(invalid)? {
                return UpdateModification::requires(vec![RelatedContract {
                    contract_instance_id: ContractInstanceId::new(
                        params.name_registry.expect("checked by check_names"),
                    ),
                    mode: RelatedMode::StateThenSubscribe,
                }]);
            }
            shard.add(new);
        }
        shard.settle();

        Ok(UpdateModification::valid(State::from(pack(&shard))))
    }

    fn summarize_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
    ) -> Result<StateSummary<'static>, ContractError> {
        let shard = read_state(state.as_ref())?;
        Ok(StateSummary::from(digest(&shard).to_vec()))
    }

    fn get_state_delta(
        parameters: Parameters<'static>,
        state: State<'static>,
        summary: StateSummary<'static>,
    ) -> Result<StateDelta<'static>, ContractError> {
        let ours = Self::summarize_state(parameters, state.clone())?;
        Ok(StateDelta::from(if ours.as_ref() == summary.as_ref() {
            Vec::new()
        } else {
            state.as_ref().to_vec()
        }))
    }
}
