//! Holds one member's profile: notes of their own posts, and votes about them.
//!
//! Anyone may deliver a note, but it must be signed by the member.

pub mod admission;

use freechan_common::v2::{NoticeAction, PostNotice, TombstoneNotice, VoteRecord, VoteTarget};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};

pub const OP_NOTICE_CAP: usize = 500;
pub const REPLY_NOTICE_CAP: usize = 2_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct UserShardParams {
    /// The member this profile is about.
    pub author_vk: [u8; 32],
    pub board_tag: String,
    #[serde(default)]
    /// Without this and the admin key, votes are refused.
    pub genesis_issuer_cert: Option<freechan_common::IssuerCert>,
    #[serde(default)]
    pub admin_pubkey: Option<[u8; 32]>,
    #[serde(default)]
    pub name_registry: Option<[u8; 32]>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct UserShardState {
    pub notices: Vec<PostNotice>,
    #[serde(default)]
    /// Voter, then this member. The newest vote counts.
    pub votes:
        std::collections::BTreeMap<[u8; 32], std::collections::BTreeMap<[u8; 32], VoteRecord>>,
    #[serde(default)]
    /// Hidden posts. Their notes stay, and clients leave them out.
    pub tombstoned: std::collections::BTreeMap<[u8; 32], TombstoneNotice>,
}

impl UserShardState {
    fn ops(&self) -> impl Iterator<Item = &PostNotice> {
        self.notices.iter().filter(|n| n.action == NoticeAction::Op)
    }
    fn replies(&self) -> impl Iterator<Item = &PostNotice> {
        self.notices
            .iter()
            .filter(|n| n.action == NoticeAction::Reply)
    }

    /// Drops the oldest notes, counting threads and replies apart.
    fn enforce_caps(&mut self) {
        let excess_ops = self.ops().count().saturating_sub(OP_NOTICE_CAP);
        if excess_ops > 0 {
            let mut op_idx: Vec<(usize, i64)> = self
                .notices
                .iter()
                .enumerate()
                .filter(|(_, n)| n.action == NoticeAction::Op)
                .map(|(i, n)| (i, n.ts))
                .collect();
            op_idx.sort_by_key(|(_, ts)| *ts);
            let drop: std::collections::BTreeSet<usize> = op_idx
                .into_iter()
                .take(excess_ops)
                .map(|(i, _)| i)
                .collect();
            let mut i = 0usize;
            self.notices.retain(|_| {
                let keep = !drop.contains(&i);
                i += 1;
                keep
            });
        }
        let excess_replies = self.replies().count().saturating_sub(REPLY_NOTICE_CAP);
        if excess_replies > 0 {
            let mut rep_idx: Vec<(usize, i64)> = self
                .notices
                .iter()
                .enumerate()
                .filter(|(_, n)| n.action == NoticeAction::Reply)
                .map(|(i, n)| (i, n.ts))
                .collect();
            rep_idx.sort_by_key(|(_, ts)| *ts);
            let drop: std::collections::BTreeSet<usize> = rep_idx
                .into_iter()
                .take(excess_replies)
                .map(|(i, _)| i)
                .collect();
            let mut i = 0usize;
            self.notices.retain(|_| {
                let keep = !drop.contains(&i);
                i += 1;
                keep
            });
        }
    }
}

fn invalid(msg: String) -> ContractError {
    ContractError::Other(format!("user-shard: {msg}"))
}

pub fn apply_notice(
    st: &mut UserShardState,
    owner: &[u8; 32],
    n: &PostNotice,
) -> Result<(), String> {
    n.verify()?;
    if &n.author != owner {
        return Err("notice author ≠ shard owner (param-bound)".to_string());
    }
    if st
        .notices
        .iter()
        .any(|m| m.reply_post_id == n.reply_post_id)
    {
        return Ok(());
    }
    st.notices.push(n.clone());
    // A fixed order, so that equal contents are equal bytes.
    st.notices.sort_by_key(|m| m.reply_post_id);
    st.enforce_caps();
    Ok(())
}

pub fn apply_vote(st: &mut UserShardState, owner: &[u8; 32], v: &VoteRecord) -> Result<(), String> {
    v.verify()?;
    let VoteTarget::Author(target) = v.target else {
        return Err(
            "post-vote delta misfiled to a user-shard (target is the thread-shard's)".into(),
        );
    };
    if target != *owner {
        return Err("vote target ≠ shard owner (the shard knows its own subject)".into());
    }
    let inner = st.votes.entry(v.voter).or_default();
    let entry = inner.entry(target);
    match entry {
        std::collections::btree_map::Entry::Occupied(mut e) => {
            let stored = e.get();
            let incoming_wins =
                v.ts > stored.ts || (v.ts == stored.ts && v.approve && !stored.approve);
            if incoming_wins {
                e.insert(v.clone());
            }
            Ok(())
        }
        std::collections::btree_map::Entry::Vacant(e) => {
            e.insert(v.clone());
            Ok(())
        }
    }
}

pub fn apply_tombstone(
    st: &mut UserShardState,
    admin: &ed25519_dalek::VerifyingKey,
    t: &TombstoneNotice,
) -> Result<(), String> {
    t.verify(admin)?;
    TombstoneNotice::union_into(&mut st.tombstoned, t);
    Ok(())
}

pub fn authenticate_tombstone(
    params: &UserShardParams,
    t: &TombstoneNotice,
) -> Result<(), ContractError> {
    let Some(admin_key) = params.admin_pubkey else {
        return Err(ContractError::Other(
            "user-shard params carry no admin key (pre-admission generation) — tombstones rejected"
                .into(),
        ));
    };
    let admin = ed25519_dalek::VerifyingKey::from_bytes(&admin_key)
        .map_err(|e| invalid(format!("bad admin key: {e}")))?;
    t.verify(&admin).map_err(invalid)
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
}

/// Only a key with a claimed name may vote.
fn check_vote_claim(
    vote: &VoteRecord,
    params: &UserShardParams,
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
fn vote_claim_needs_related(params: &UserShardParams, registry: Option<&VerifiedRegistry>) -> bool {
    params.name_registry.is_some() && registry.is_none()
}

pub struct UserShardContract;

pub fn authenticate_vote(
    params: &UserShardParams,
    v: &VoteRecord,
    registry: Option<&VerifiedRegistry>,
) -> Result<(), ContractError> {
    let (Some(admin_key), Some(cert)) = (params.admin_pubkey, &params.genesis_issuer_cert) else {
        return Err(ContractError::Other(
            "user-shard params carry no admission cert (pre-vote generation) — votes rejected"
                .into(),
        ));
    };
    let admin = ed25519_dalek::VerifyingKey::from_bytes(&admin_key)
        .map_err(|e| invalid(format!("bad admin key: {e}")))?;
    admission::check_credential_against(&v.credential, cert, &admin)
        .map_err(|e| invalid(e.to_string()))?;
    if v.credential.author_bytes() != Some(v.voter) {
        return Err(invalid(
            "credential author does not match vote voter".into(),
        ));
    }
    check_vote_claim(v, params, registry).map_err(invalid)
}

fn decode_state(bytes: &[u8]) -> Result<UserShardState, ContractError> {
    ciborium::de::from_reader(bytes).map_err(|e| invalid(format!("state CBOR: {e}")))
}

fn encode_state(st: &UserShardState) -> Result<Vec<u8>, ContractError> {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(st, &mut buf).map_err(|e| invalid(format!("state CBOR: {e}")))?;
    Ok(buf)
}

#[contract]
impl ContractInterface for UserShardContract {
    fn validate_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
        _related: RelatedContracts<'static>,
    ) -> Result<ValidateResult, ContractError> {
        if state.as_ref().is_empty() {
            return Ok(ValidateResult::Valid);
        }
        let params: UserShardParams = ciborium::de::from_reader(_parameters.as_ref())
            .map_err(|e| invalid(format!("params CBOR: {e}")))?;
        let st = decode_state(&state)?;
        let owner = params.author_vk;
        let admin = params
            .admin_pubkey
            .map(|k| ed25519_dalek::VerifyingKey::from_bytes(&k))
            .transpose()
            .map_err(|e| invalid(format!("bad admin key: {e}")))?;
        let mut seen = std::collections::BTreeSet::new();
        let (mut ops, mut replies) = (0usize, 0usize);
        for n in &st.notices {
            n.verify().map_err(invalid)?;
            if n.author != owner {
                return Err(invalid("foreign notice in a param-bound shard".to_string()));
            }
            if !seen.insert(n.reply_post_id) {
                return Err(invalid("duplicate notice in state".to_string()));
            }
            match n.action {
                NoticeAction::Op => ops += 1,
                NoticeAction::Reply => replies += 1,
            }
        }
        for (voter, inner) in &st.votes {
            for (target_key, v) in inner {
                v.verify().map_err(invalid)?;
                if let (Some(admin), Some(cert)) = (&admin, &params.genesis_issuer_cert) {
                    admission::check_credential_against(&v.credential, cert, admin)
                        .map_err(|e| invalid(e.to_string()))?;
                }
                if v.voter != *voter {
                    return Err(invalid("vote record under foreign voter key".into()));
                }
                let VoteTarget::Author(target) = v.target else {
                    return Err(invalid("post-vote record in a user-shard".into()));
                };
                if target != owner || target_key != &target {
                    return Err(invalid("vote target ≠ shard owner".into()));
                }
            }
        }
        match &admin {
            Some(admin) => {
                for (post_key, t) in &st.tombstoned {
                    t.verify(admin).map_err(invalid)?;
                    if post_key != &t.post_id {
                        return Err(invalid(
                            "tombstone record under foreign post key".to_string(),
                        ));
                    }
                }
            }
            None if !st.tombstoned.is_empty() => {
                return Err(invalid(
                    "tombstone markers in state under pre-admission params".to_string(),
                ));
            }
            None => {}
        }
        if ops > OP_NOTICE_CAP || replies > REPLY_NOTICE_CAP {
            return Err(invalid("cap violation in state".to_string()));
        }
        Ok(ValidateResult::Valid)
    }

    fn update_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        data: Vec<UpdateData<'static>>,
    ) -> Result<UpdateModification<'static>, ContractError> {
        let params: UserShardParams = ciborium::de::from_reader(parameters.as_ref())
            .map_err(|e| invalid(format!("params CBOR: {e}")))?;
        let mut st: UserShardState = if state.as_ref().is_empty() {
            UserShardState::default()
        } else {
            decode_state(&state)?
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
        let tombstone_admin = params
            .admin_pubkey
            .map(|k| ed25519_dalek::VerifyingKey::from_bytes(&k))
            .transpose()
            .map_err(|e| invalid(format!("bad admin key: {e}")))?;
        let request_registry = || -> Result<UpdateModification<'static>, ContractError> {
            let id = params.name_registry.unwrap();
            UpdateModification::requires(vec![RelatedContract {
                contract_instance_id: ContractInstanceId::new(id),
                mode: RelatedMode::StateThenSubscribe,
            }])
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
            if let Ok(peer) = ciborium::de::from_reader::<UserShardState, _>(&bytes[..]) {
                for n in peer.notices {
                    apply_notice(&mut st, &params.author_vk, &n).map_err(invalid)?;
                }
                if !peer.votes.is_empty() && vote_claim_needs_related(&params, registry.as_ref()) {
                    return request_registry();
                }
                for inner in peer.votes.values() {
                    for v in inner.values() {
                        authenticate_vote(&params, v, registry.as_ref())?;
                        apply_vote(&mut st, &params.author_vk, v).map_err(invalid)?;
                    }
                }
                for t in peer.tombstoned.values() {
                    let admin = tombstone_admin.as_ref().ok_or_else(|| {
                        invalid(
                            "user-shard params carry no admin key (pre-admission generation) — tombstones rejected"
                                .to_string(),
                        )
                    })?;
                    apply_tombstone(&mut st, admin, t).map_err(invalid)?;
                }
                continue;
            }
            if bytes[0] == freechan_common::v2::ENVELOPE_VERSION {
                let envelope: freechan_common::v2::DeltaEnvelope =
                    freechan_common::v2::DeltaEnvelope::decode(&bytes).map_err(invalid)?;
                match envelope.payload {
                    freechan_common::v2::DeltaPayload::Vote(v) => {
                        if vote_claim_needs_related(&params, registry.as_ref()) {
                            return request_registry();
                        }
                        authenticate_vote(&params, &v, registry.as_ref())?;
                        apply_vote(&mut st, &params.author_vk, &v).map_err(invalid)?;
                    }
                    other => {
                        return Err(invalid(format!(
                            "envelope delta {other:?} does not target a user-shard"
                        )))
                    }
                }
                continue;
            }
            let n: Result<PostNotice, _> = ciborium::de::from_reader(&bytes[..]);
            let n = match n {
                Ok(n) => n,
                Err(e) => {
                    // The two kinds have different fields, so one is never read as the other.
                    let t: TombstoneNotice = ciborium::de::from_reader(&bytes[..])
                        .map_err(|_| invalid(format!("delta CBOR: {e}")))?;
                    let admin = tombstone_admin.as_ref().ok_or_else(|| {
                        invalid(
                            "user-shard params carry no admin key (pre-admission generation) — tombstones rejected"
                                .to_string(),
                        )
                    })?;
                    apply_tombstone(&mut st, admin, &t).map_err(invalid)?;
                    continue;
                }
            };
            apply_notice(&mut st, &params.author_vk, &n).map_err(invalid)?;
        }
        let buf = encode_state(&st)?;
        Ok(UpdateModification::valid(State::from(buf)))
    }

    fn summarize_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
    ) -> Result<StateSummary<'static>, ContractError> {
        let st = decode_state(state.as_ref())?;
        let mut ids: Vec<[u8; 32]> = st.notices.iter().map(|n| n.reply_post_id).collect();
        ids.sort();
        let mut sum = Vec::with_capacity(ids.len() * 32);
        for id in ids {
            sum.extend_from_slice(&id);
        }
        for (voter, inner) in &st.votes {
            for (target_key, v) in inner {
                sum.extend_from_slice(voter);
                sum.extend_from_slice(target_key);
                sum.push(v.approve as u8);
                sum.extend_from_slice(&v.ts.to_le_bytes());
            }
        }
        for id in st.tombstoned.keys() {
            sum.extend_from_slice(id);
        }
        Ok(StateSummary::from(sum))
    }

    fn get_state_delta(
        _parameters: Parameters<'static>,
        state: State<'static>,
        summary: StateSummary<'static>,
    ) -> Result<StateDelta<'static>, ContractError> {
        let ours = Self::summarize_state(_parameters, state.clone())?;
        if ours.as_ref() == summary.as_ref() && !state.as_ref().is_empty() {
            Ok(StateDelta::from(Vec::new()))
        } else {
            Ok(StateDelta::from(state.as_ref().to_vec()))
        }
    }
}
