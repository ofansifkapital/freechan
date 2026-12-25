//! Holds one thread: its first post, replies, votes, quotes from other threads,
//! bans, hidden posts, and whether it is closed.
//!
//! Merging only adds records, so that copies agree in whatever order they arrive.

pub mod admission;

use freechan_common::v2::{
    BanRecord, DeltaEnvelope, DeltaPayload, PostV2, QuoteAttestation, TombstoneRecordV2,
    VoteRecord, VoteTarget,
};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Posts in a thread, the first included.
pub const MAX_REPLIES: usize = 500;
/// A backstop. A full thread is far below it.
const REFUSE_SIZE: usize = 45 * 1024 * 1024;
/// Limits how much one key can add to a thread through quotes.
pub const MAX_ATTESTATIONS_PER_AUTHOR: usize = 32;

pub struct ThreadShard;

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
pub struct ThreadShardParams {
    pub admin_pubkey: [u8; 32],
    pub genesis_issuer_cert: freechan_common::IssuerCert,
    /// The ID of the first post, which fixes that post for good.
    pub thread_id: [u8; 32],
    pub board_tag: String,
    #[serde(default)]
    /// Address of the names contract. Without it, names are not checked and votes are refused.
    pub name_registry: Option<[u8; 32]>,
}

pub struct ShardParams {
    pub admin_pubkey: [u8; 32],
    pub thread_id: [u8; 32],
    pub genesis_cert: freechan_common::IssuerCert,
    pub name_registry: Option<[u8; 32]>,
}

fn parse_params(params: &[u8]) -> Result<ShardParams, ContractError> {
    let p: ThreadShardParams =
        ciborium::de::from_reader(params).map_err(|e| invalid(format!("params CBOR: {e}")))?;
    Ok(ShardParams {
        admin_pubkey: p.admin_pubkey,
        thread_id: p.thread_id,
        name_registry: p.name_registry,
        genesis_cert: p.genesis_issuer_cert,
    })
}

fn invalid(msg: String) -> ContractError {
    ContractError::Other(format!("thread-shard: {msg}"))
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ThreadShardState {
    #[serde(default)]
    pub op: Option<PostV2>,
    #[serde(default)]
    pub replies: BTreeMap<[u8; 32], PostV2>,
    #[serde(default)]
    /// Quoted post, and the quotes of it.
    pub backlinks: BTreeMap<[u8; 32], Vec<QuoteAttestation>>,
    #[serde(default)]
    pub bans: BTreeMap<[u8; 32], BanRecord>,
    #[serde(default)]
    pub tombstones: BTreeMap<[u8; 32], TombstoneRecordV2>,
    #[serde(default)]
    /// Voter, then post. The newest vote counts.
    pub votes: BTreeMap<[u8; 32], BTreeMap<[u8; 32], VoteRecord>>,
    #[serde(default)]
    /// Once closed, always closed.
    pub closed: bool,
}

impl ThreadShardState {
    pub fn reply_count(&self) -> usize {
        self.replies.len() + if self.op.is_some() { 1 } else { 0 }
    }

    pub fn post_exists(&self, post_id: &[u8; 32]) -> bool {
        self.op
            .as_ref()
            .map(|p| p.post_id() == *post_id)
            .unwrap_or(false)
            || self.replies.contains_key(post_id)
    }

    fn estimated_size(&self) -> usize {
        let op = self.op.as_ref().map(|p| p.body.content.len()).unwrap_or(0);
        let replies: usize = self
            .replies
            .values()
            .map(|p| p.body.content.len() + 200)
            .sum();
        let backlinks: usize = self.backlinks.values().map(|v| v.len() * 112).sum();
        op + replies
            + backlinks
            + self.bans.len() * 300
            + self.tombstones.len() * 300
            + self.votes.len() * 160
    }
}

/// Adds one record that `authenticate` has accepted.
pub fn apply_payload(state: &mut ThreadShardState, payload: &DeltaPayload) -> Result<(), String> {
    match payload {
        DeltaPayload::Post(post) => {
            let id = post.post_id();
            if post.is_op() {
                match &state.op {
                    None => state.op = Some(post.clone()),
                    Some(existing) => {
                        if existing.post_id() != id {
                            return Err("thread already has an OP".into());
                        }
                    }
                }
            } else {
                if state.closed {
                    return Err("thread closed".into());
                }
                if state.reply_count() >= MAX_REPLIES {
                    return Err(format!("bump limit reached ({MAX_REPLIES} posts)"));
                }
                match state.replies.get(&id) {
                    Some(existing) => {
                        if existing != post {
                            return Err(
                                "BLAKE3 collision attempt: different post under same id".into()
                            );
                        }
                    }
                    None => {
                        state.replies.insert(id, post.clone());
                    }
                }
            }
            Ok(())
        }
        DeltaPayload::QuoteAttestation(att) => {
            let (src, tgt) = att.dedup_key();
            if state
                .backlinks
                .get(&tgt)
                .map(|v| v.iter().any(|e| e.dedup_key() == (src, tgt)))
                .unwrap_or(false)
            {
                return Ok(());
            }
            let author_count = state
                .backlinks
                .values()
                .flat_map(|v| v.iter())
                .filter(|e| e.author == att.author)
                .count();
            if author_count >= MAX_ATTESTATIONS_PER_AUTHOR {
                return Err(format!(
                    "attestation cap reached ({MAX_ATTESTATIONS_PER_AUTHOR} per author)"
                ));
            }
            state.backlinks.entry(tgt).or_default().push(*att);
            Ok(())
        }
        DeltaPayload::Tombstone(t) => {
            state.tombstones.insert(t.post_id, t.clone());
            Ok(())
        }
        DeltaPayload::Ban(b) => match state.bans.get(&b.author) {
            Some(existing) if existing.timestamp >= b.timestamp => Ok(()),
            _ => {
                state.bans.insert(b.author, b.clone());
                Ok(())
            }
        },
        DeltaPayload::CloseThread { .. } => {
            // Closing stops replies, not votes.
            state.closed = true;
            Ok(())
        }
        DeltaPayload::Vote(vote) => {
            let VoteTarget::Post(post_id) = vote.target else {
                return Err("author-vote delta misfiled to a thread-shard".into());
            };
            if !state.post_exists(&post_id) {
                return Err("vote for unknown post_id (the shard knows its own posts)".into());
            }
            let inner = state.votes.entry(vote.voter).or_default();
            let entry = inner.entry(post_id);
            match entry {
                std::collections::btree_map::Entry::Occupied(mut e) => {
                    let stored = e.get();
                    let incoming_wins = vote.ts > stored.ts
                        || (vote.ts == stored.ts && vote.approve && !stored.approve);
                    if incoming_wins {
                        e.insert(vote.clone());
                    }
                    Ok(())
                }
                std::collections::btree_map::Entry::Vacant(e) => {
                    e.insert(vote.clone());
                    Ok(())
                }
            }
        }
        DeltaPayload::RegisterThread(_) | DeltaPayload::PostNotice(_) => {
            Err("thread registration/notice deltas do not target a thread-shard".to_string())
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
/// The contents of the names contract. Copied here because two contracts cannot be
/// linked into one program.
pub struct NameRegistryMirror {
    pub claims: std::collections::BTreeMap<[u8; 32], NameClaimMirror>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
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
        let vk_k = ed25519_dalek::VerifyingKey::from_bytes(vk)
            .map_err(|_| "bad registry key".to_string())?;
        vk_k.verify_strict(&body, &claim.signature)
            .map_err(|e| format!("registry claim signature invalid: {e}"))?;
    }
    Ok(())
}

/// Names whose signatures were all checked. The only way to make one is `verify`.
pub struct VerifiedRegistry<'a>(&'a NameRegistryMirror);

impl<'a> VerifiedRegistry<'a> {
    pub fn verify(reg: &'a NameRegistryMirror) -> Result<Self, String> {
        verify_registry_state(reg).map_err(|e| format!("registry state invalid: {e}"))?;
        Ok(VerifiedRegistry(reg))
    }

    pub fn contains(&self, voter: &[u8; 32]) -> bool {
        self.0.claims.contains_key(voter)
    }

    pub fn claim_for(&self, author: &[u8; 32]) -> Option<&NameClaimMirror> {
        self.0.claims.get(author)
    }
}

/// Only a key with a claimed name may vote.
fn check_vote_claim(
    vote: &VoteRecord,
    params: &ShardParams,
    registry: Option<&VerifiedRegistry>,
) -> Result<(), String> {
    if params.name_registry.is_none() {
        return Err(
            "vote rejected: shard params carry no name-registry — votes require a claimed name"
                .to_string(),
        );
    }
    let Some(reg) = registry else {
        return Err(
            "name-registry state not supplied for the vote claim check; RequestRelated".to_string(),
        );
    };
    if reg.contains(&vote.voter) {
        Ok(())
    } else {
        Err("vote rejected: voter has no claimed name".to_string())
    }
}

/// True if Freenet must fetch the names first. Then the batch is tried again.
fn vote_claim_needs_related(params: &ShardParams, registry: Option<&VerifiedRegistry>) -> bool {
    params.name_registry.is_some() && registry.is_none()
}

fn payload_consults_registry(payload: &DeltaPayload) -> bool {
    match payload {
        DeltaPayload::Vote(_) => true,
        DeltaPayload::Post(post) => post.body.author_name.is_some(),
        _ => false,
    }
}

fn check_name_binding(
    post: &PostV2,
    params: &ShardParams,
    registry: Option<&VerifiedRegistry>,
) -> Result<(), String> {
    let Some(name) = post.body.author_name.as_deref() else {
        return Ok(());
    };
    if params.name_registry.is_none() {
        return Ok(());
    }
    let Some(reg) = registry else {
        return Err("name-registry state not supplied; RequestRelated".to_string());
    };
    match reg.claim_for(&post.body.author) {
        Some(claim) if claim.name == name => Ok(()),
        Some(claim) => Err(format!("post name `{name}` != claimed `{}`", claim.name)),
        None => Err(format!("author has no claimed name but posts `{name}`")),
    }
}

/// Checks signatures, the credential, and bans.
pub fn authenticate(
    state: &ThreadShardState,
    params: &ShardParams,
    envelope: &DeltaEnvelope,
    registry: Option<&VerifiedRegistry>,
) -> Result<(), String> {
    let admin = ed25519_dalek::VerifyingKey::from_bytes(&params.admin_pubkey)
        .map_err(|e| format!("bad admin key in params: {e}"))?;
    match &envelope.payload {
        DeltaPayload::Post(post) => {
            if state.bans.contains_key(&post.body.author) {
                return Err("author is banned from this thread".into());
            }
            post.verify_signature()?;
            post.body.validate_structure()?;
            if post.is_op() {
                let tid = freechan_common::v2::thread_id_from_op(&post.body);
                if tid != params.thread_id {
                    return Err("OP's thread_id does not match shard parameters".into());
                }
            }
            crate::admission::check_credential_against(
                &post.credential,
                &params.genesis_cert,
                &admin,
            )
            .map_err(|e| e.to_string())?;
            if post.credential.author_bytes() != Some(post.body.author) {
                return Err("credential author does not match post author".into());
            }
            check_name_binding(post, params, registry)
        }
        DeltaPayload::QuoteAttestation(att) => {
            att.verify()?;
            Ok(())
        }
        DeltaPayload::Tombstone(t) => t.verify(&admin),
        DeltaPayload::Ban(b) => b.verify(&admin),
        DeltaPayload::CloseThread { signature } => admin
            .verify_strict(b"freechan:close:v2:", signature)
            .map_err(|e| format!("invalid CloseThread signature: {e}")),
        DeltaPayload::Vote(vote) => {
            vote.verify()?;
            crate::admission::check_credential_against(
                &vote.credential,
                &params.genesis_cert,
                &admin,
            )
            .map_err(|e| e.to_string())?;
            if vote.credential.author_bytes() != Some(vote.voter) {
                return Err("credential author does not match vote voter".into());
            }
            check_vote_claim(vote, params, registry)
        }
        DeltaPayload::RegisterThread(_) | DeltaPayload::PostNotice(_) => {
            Err("thread registration/notice deltas do not target a thread-shard".to_string())
        }
    }
}

fn decode_envelope(bytes: &[u8]) -> Result<DeltaEnvelope, ContractError> {
    DeltaEnvelope::decode(bytes).map_err(invalid)
}

#[contract]
impl ContractInterface for ThreadShard {
    fn validate_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        _related: RelatedContracts<'static>,
    ) -> Result<ValidateResult, ContractError> {
        let params = parse_params(parameters.as_ref())?;
        let bytes = state.as_ref();
        if bytes.is_empty() {
            return Ok(ValidateResult::Valid);
        }
        let shard: ThreadShardState =
            ciborium::de::from_reader(bytes).map_err(|e| invalid(format!("state CBOR: {e}")))?;
        validate_full_state(&shard, &params)?;
        Ok(ValidateResult::Valid)
    }

    fn update_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        data: Vec<UpdateData<'static>>,
    ) -> Result<UpdateModification<'static>, ContractError> {
        let params = parse_params(parameters.as_ref())?;
        let mut shard: ThreadShardState = if state.as_ref().is_empty() {
            ThreadShardState::default()
        } else {
            ciborium::de::from_reader(state.as_ref())
                .map_err(|e| invalid(format!("state CBOR: {e}")))?
        };

        let mut registry_mirror: Option<NameRegistryMirror> = None;
        for update in &data {
            if let UpdateData::RelatedState { related_to, state } = update {
                if Some(related_to.as_bytes()) == params.name_registry.as_ref().map(|b| &b[..]) {
                    let reg: NameRegistryMirror = ciborium::de::from_reader(state.as_ref())
                        .map_err(|e| invalid(format!("registry CBOR: {e}")))?;
                    registry_mirror = Some(reg);
                }
            }
        }
        let registry: Option<VerifiedRegistry<'_>> = match &registry_mirror {
            Some(r) => Some(VerifiedRegistry::verify(r).map_err(invalid)?),
            None => None,
        };

        for update in data {
            let bytes: Vec<u8> = match update {
                UpdateData::Delta(d) => d.as_ref().to_vec(),
                UpdateData::State(s) => s.as_ref().to_vec(),
                // Freenet sends the whole batch again with the names added. They were read above.
                UpdateData::RelatedState { related_to, .. } => {
                    if Some(related_to.as_bytes()) == params.name_registry.as_ref().map(|b| &b[..])
                    {
                        continue;
                    }
                    return Err(invalid(format!(
                        "unsupported related contract in update batch: {related_to:?}"
                    )));
                }
                other => return Err(invalid(format!("unsupported update variant: {other:?}"))),
            };
            // Freenet passes the empty contents of a new box through here.
            if bytes.is_empty() {
                continue;
            }
            if bytes.first() == Some(&freechan_common::v2::ENVELOPE_VERSION) {
                let envelope = decode_envelope(&bytes)?;
                if payload_consults_registry(&envelope.payload)
                    && vote_claim_needs_related(&params, registry.as_ref())
                {
                    let id = params.name_registry.unwrap();
                    return UpdateModification::requires(vec![RelatedContract {
                        contract_instance_id: ContractInstanceId::new(id),
                        mode: RelatedMode::StateThenSubscribe,
                    }]);
                }
                authenticate(&shard, &params, &envelope, registry.as_ref()).map_err(invalid)?;
                apply_payload(&mut shard, &envelope.payload).map_err(invalid)?;
            } else {
                let peer: ThreadShardState = ciborium::de::from_reader(&bytes[..])
                    .map_err(|e| invalid(format!("neither envelope nor state CBOR: {e}")))?;
                let peer_consults_registry = !peer.votes.is_empty()
                    || peer
                        .op
                        .as_ref()
                        .is_some_and(|p| p.body.author_name.is_some())
                    || peer.replies.values().any(|p| p.body.author_name.is_some());
                if peer_consults_registry && vote_claim_needs_related(&params, registry.as_ref()) {
                    let id = params.name_registry.unwrap();
                    return UpdateModification::requires(vec![RelatedContract {
                        contract_instance_id: ContractInstanceId::new(id),
                        mode: RelatedMode::StateThenSubscribe,
                    }]);
                }
                merge_states(&mut shard, &peer, &params, registry.as_ref())?;
            }
        }

        let estimated = shard.estimated_size();
        if estimated > REFUSE_SIZE {
            return Err(invalid(format!(
                "state estimate {estimated} exceeds the {REFUSE_SIZE}-byte refusal margin"
            )));
        }

        let mut out = Vec::new();
        ciborium::ser::into_writer(&shard, &mut out).expect("infallible CBOR (Vec sink)");
        Ok(UpdateModification::valid(State::from(out)))
    }

    fn summarize_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
    ) -> Result<StateSummary<'static>, ContractError> {
        let shard: ThreadShardState = if state.as_ref().is_empty() {
            ThreadShardState::default()
        } else {
            ciborium::de::from_reader(state.as_ref())
                .map_err(|e| invalid(format!("state CBOR: {e}")))?
        };
        let mut summary = Vec::with_capacity(1 + shard.reply_count() * 32);
        summary.push(shard.closed as u8);
        if let Some(op) = &shard.op {
            summary.extend_from_slice(&op.post_id());
        }
        for id in shard.replies.keys() {
            summary.extend_from_slice(id);
        }
        for (tgt, atts) in &shard.backlinks {
            summary.extend_from_slice(tgt);
            summary.push(atts.len() as u8);
        }
        for id in shard.tombstones.keys() {
            summary.extend_from_slice(id);
        }
        for author in shard.bans.keys() {
            summary.extend_from_slice(author);
        }
        for (voter, inner) in &shard.votes {
            for (target_key, v) in inner {
                summary.extend_from_slice(voter);
                summary.extend_from_slice(target_key);
                summary.push(v.approve as u8);
                summary.extend_from_slice(&v.ts.to_le_bytes());
            }
        }
        Ok(StateSummary::from(summary))
    }

    fn get_state_delta(
        parameters: Parameters<'static>,
        state: State<'static>,
        summary: StateSummary<'static>,
    ) -> Result<StateDelta<'static>, ContractError> {
        let ours = Self::summarize_state(parameters, state.clone())?;
        if ours.as_ref() == summary.as_ref() && !state.as_ref().is_empty() {
            Ok(StateDelta::from(Vec::new()))
        } else {
            Ok(StateDelta::from(state.as_ref().to_vec()))
        }
    }
}

/// Checks contents that arrive as a whole.
pub fn validate_full_state(
    shard: &ThreadShardState,
    params: &ShardParams,
) -> Result<(), ContractError> {
    let admin = ed25519_dalek::VerifyingKey::from_bytes(&params.admin_pubkey)
        .map_err(|e| invalid(format!("bad admin key: {e}")))?;
    if let Some(op) = &shard.op {
        op.verify_signature().map_err(invalid)?;
        op.body.validate_structure().map_err(invalid)?;
        let tid = freechan_common::v2::thread_id_from_op(&op.body);
        if tid != params.thread_id {
            return Err(invalid("OP thread_id mismatch".into()));
        }
        crate::admission::check_credential_against(&op.credential, &params.genesis_cert, &admin)?;
    }
    for post in shard.replies.values() {
        // Posts by a banned author are allowed here: a ban stops new posts, not old ones.
        post.verify_signature().map_err(invalid)?;
        post.body.validate_structure().map_err(invalid)?;
        crate::admission::check_credential_against(&post.credential, &params.genesis_cert, &admin)?;
    }
    for atts in shard.backlinks.values() {
        for att in atts {
            att.verify().map_err(invalid)?;
        }
    }
    for t in shard.tombstones.values() {
        t.verify(&admin).map_err(invalid)?;
    }
    for b in shard.bans.values() {
        b.verify(&admin).map_err(invalid)?;
    }
    for (voter, inner) in &shard.votes {
        for v in inner.values() {
            v.verify().map_err(invalid)?;
            crate::admission::check_credential_against(
                &v.credential,
                &params.genesis_cert,
                &admin,
            )?;
            if v.credential.author_bytes() != Some(*voter) {
                return Err(invalid(
                    "credential author does not match vote voter".into(),
                ));
            }
            let VoteTarget::Post(post_id) = &v.target else {
                return Err(invalid("author-vote record in a thread-shard".into()));
            };
            if !shard.post_exists(post_id) {
                return Err(invalid("vote for unknown post_id".into()));
            }
        }
    }
    if shard.reply_count() > MAX_REPLIES {
        return Err(invalid(format!(
            "reply count exceeds bump limit {MAX_REPLIES}"
        )));
    }
    Ok(())
}

/// Adds what another copy has and ours lacks. Checks each record, but not whether the admin
/// closed the thread.
pub fn merge_states(
    ours: &mut ThreadShardState,
    theirs: &ThreadShardState,
    params: &ShardParams,
    registry: Option<&VerifiedRegistry>,
) -> Result<(), ContractError> {
    if let Some(op) = &theirs.op {
        let payload = DeltaPayload::Post(op.clone());
        if ours.op.is_none() || ours.op.as_ref().map(|p| p.post_id()) != Some(op.post_id()) {
            authenticate(
                ours,
                params,
                &DeltaEnvelope {
                    payload: payload.clone(),
                },
                registry,
            )
            .map_err(invalid)?;
            apply_payload(ours, &payload).map_err(invalid)?;
        }
    }
    for post in theirs.replies.values() {
        if !ours.replies.contains_key(&post.post_id()) {
            let payload = DeltaPayload::Post(post.clone());
            authenticate(
                ours,
                params,
                &DeltaEnvelope {
                    payload: payload.clone(),
                },
                registry,
            )
            .map_err(invalid)?;
            apply_payload(ours, &payload).map_err(invalid)?;
        }
    }
    for (tgt, atts) in &theirs.backlinks {
        for att in atts {
            if !ours
                .backlinks
                .get(tgt)
                .map(|v| v.iter().any(|e| e.dedup_key() == att.dedup_key()))
                .unwrap_or(false)
            {
                let payload = DeltaPayload::QuoteAttestation(*att);
                authenticate(
                    ours,
                    params,
                    &DeltaEnvelope {
                        payload: payload.clone(),
                    },
                    registry,
                )
                .map_err(invalid)?;
                apply_payload(ours, &payload).map_err(invalid)?;
            }
        }
    }
    for t in theirs.tombstones.values() {
        let payload = DeltaPayload::Tombstone(t.clone());
        authenticate(
            ours,
            params,
            &DeltaEnvelope {
                payload: payload.clone(),
            },
            registry,
        )
        .map_err(invalid)?;
        apply_payload(ours, &payload).map_err(invalid)?;
    }
    for b in theirs.bans.values() {
        let payload = DeltaPayload::Ban(b.clone());
        authenticate(
            ours,
            params,
            &DeltaEnvelope {
                payload: payload.clone(),
            },
            registry,
        )
        .map_err(invalid)?;
        apply_payload(ours, &payload).map_err(invalid)?;
    }
    if theirs.closed {
        ours.closed = true;
    }
    for inner in theirs.votes.values() {
        for v in inner.values() {
            let payload = DeltaPayload::Vote(v.clone());
            authenticate(
                ours,
                params,
                &DeltaEnvelope {
                    payload: payload.clone(),
                },
                registry,
            )
            .map_err(invalid)?;
            apply_payload(ours, &payload).map_err(invalid)?;
        }
    }
    Ok(())
}
