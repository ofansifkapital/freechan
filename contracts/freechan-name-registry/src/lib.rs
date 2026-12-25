//! Holds the names that members claimed. The first claim of a name counts, and a
//! key can claim only one. Only the admin can remove a claim.

use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_NAME_LEN: usize = 24;

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[derive(Serialize, Deserialize)]
pub struct NameRegistryParams {
    pub admin_pubkey: [u8; 32],
    pub genesis_issuer_cert: freechan_common::IssuerCert,
    pub board_tag: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ClaimName {
    pub author: [u8; 32],
    pub name: String,
    pub ts: i64,
    pub signature: ed25519_dalek::Signature,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct RemoveName {
    pub author_vk: [u8; 32],
    pub signature: ed25519_dalek::Signature,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum RegistryDelta {
    Claim(ClaimName),
    Remove(RemoveName),
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct RegistryState {
    pub claims: BTreeMap<[u8; 32], ClaimName>,
}

impl RegistryState {
    pub fn holder_of(&self, name: &str) -> Option<[u8; 32]> {
        self.claims
            .iter()
            .find(|(_, c)| c.name == name)
            .map(|(vk, _)| *vk)
    }
}

pub fn claim_signing_bytes(author: &[u8; 32], name: &str, ts: i64) -> Vec<u8> {
    let mut b = Vec::with_capacity(16 + name.len() + 8);
    b.extend_from_slice(b"freechan:claimname:v1:");
    b.extend_from_slice(author);
    b.extend_from_slice(name.as_bytes());
    b.extend_from_slice(&ts.to_le_bytes());
    b
}

pub fn remove_signing_bytes(author_vk: &[u8; 32]) -> Vec<u8> {
    let mut b = Vec::with_capacity(48);
    b.extend_from_slice(b"freechan:removename:v1:");
    b.extend_from_slice(author_vk);
    b
}

pub fn apply_delta(
    state: &mut RegistryState,
    params_admin: &ed25519_dalek::VerifyingKey,
    delta: &RegistryDelta,
) -> Result<(), String> {
    match delta {
        RegistryDelta::Claim(c) => {
            if !valid_name(&c.name) {
                return Err(format!(
                    "invalid name: charset/length (≤ {MAX_NAME_LEN}, [a-z0-9_])"
                ));
            }
            let pubk = ed25519_dalek::VerifyingKey::from_bytes(&c.author)
                .map_err(|_| "bad author key".to_string())?;
            if pubk
                .verify_strict(&claim_signing_bytes(&c.author, &c.name, c.ts), &c.signature)
                .is_err()
            {
                return Err("claim signature invalid".into());
            }
            if let Some(existing) = state.claims.get(&c.author) {
                if existing.name == c.name && existing.ts == c.ts {
                    return Ok(());
                }
                return Err(format!(
                    "author key already claimed `{}` (immutable once claimed)",
                    existing.name
                ));
            }
            if state.holder_of(&c.name).is_some() {
                return Err(format!("name `{}` already claimed by another key", c.name));
            }
            state.claims.insert(c.author, c.clone());
            Ok(())
        }
        RegistryDelta::Remove(r) => {
            let sig_ok = params_admin
                .verify_strict(&remove_signing_bytes(&r.author_vk), &r.signature)
                .is_ok();
            if !sig_ok {
                return Err("RemoveName signature invalid (admin-only)".into());
            }
            if state.claims.remove(&r.author_vk).is_none() {
                return Ok(());
            }
            Ok(())
        }
    }
}

fn invalid(msg: String) -> ContractError {
    ContractError::Other(format!("name-registry: {msg}"))
}

fn parse_params(params: &[u8]) -> Result<NameRegistryParams, ContractError> {
    ciborium::de::from_reader(params).map_err(|e| invalid(format!("params CBOR: {e}")))
}

fn admin_vk(p: &NameRegistryParams) -> Result<ed25519_dalek::VerifyingKey, ContractError> {
    ed25519_dalek::VerifyingKey::from_bytes(&p.admin_pubkey)
        .map_err(|e| invalid(format!("bad admin key: {e}")))
}

fn decode_state(state: &State<'static>) -> Result<RegistryState, ContractError> {
    ciborium::de::from_reader(state.as_ref()).map_err(|e| invalid(format!("state CBOR: {e}")))
}

fn encode_state(st: &RegistryState) -> Result<Vec<u8>, ContractError> {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(st, &mut buf).map_err(|e| invalid(format!("state CBOR: {e}")))?;
    Ok(buf)
}

pub struct NameRegistryContract;

#[contract]
impl ContractInterface for NameRegistryContract {
    fn validate_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
        _related: RelatedContracts<'static>,
    ) -> Result<ValidateResult, ContractError> {
        if state.as_ref().is_empty() {
            return Ok(ValidateResult::Valid);
        }
        let st = decode_state(&state)?;
        // The map allows one claim per key. This checks that each name is held once.
        let mut names: BTreeMap<&str, [u8; 32]> = BTreeMap::new();
        for (vk, c) in &st.claims {
            if !valid_name(&c.name) {
                return Err(invalid(format!("invalid stored name `{}`", c.name)));
            }
            if *vk != c.author {
                return Err(invalid("claim author ≠ map key".to_string()));
            }
            let pubk = ed25519_dalek::VerifyingKey::from_bytes(&c.author)
                .map_err(|e| invalid(format!("bad author key: {e}")))?;
            pubk.verify_strict(&claim_signing_bytes(&c.author, &c.name, c.ts), &c.signature)
                .map_err(|_| invalid("stored claim signature invalid".to_string()))?;
            if names.insert(c.name.as_str(), *vk).is_some() {
                return Err(invalid(format!("duplicate name `{}` in state", c.name)));
            }
        }
        Ok(ValidateResult::Valid)
    }

    fn update_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        data: Vec<UpdateData<'static>>,
    ) -> Result<UpdateModification<'static>, ContractError> {
        let params = parse_params(parameters.as_ref())?;
        let admin = admin_vk(&params)?;
        let mut st: RegistryState = if state.as_ref().is_empty() {
            RegistryState::default()
        } else {
            decode_state(&state)?
        };

        for update in data {
            match update {
                UpdateData::Delta(d) => {
                    let delta: RegistryDelta = ciborium::de::from_reader(d.as_ref())
                        .map_err(|e| invalid(format!("delta CBOR: {e}")))?;
                    apply_delta(&mut st, &admin, &delta).map_err(invalid)?;
                }
                UpdateData::State(s) => {
                    let bytes = s.as_ref();
                    // Freenet passes the empty contents of a new box through here.
                    if bytes.is_empty() {
                        continue;
                    }
                    let peer: RegistryState = ciborium::de::from_reader(bytes)
                        .map_err(|e| invalid(format!("state CBOR: {e}")))?;
                    for (vk, claim) in peer.claims {
                        if let Some(existing) = st.claims.get(&vk) {
                            if existing != &claim {
                                return Err(invalid(
                                    "state PUT: conflicting claim for the same key".into(),
                                ));
                            }
                            continue;
                        }
                        st.claims.insert(vk, claim);
                    }
                }
                other => return Err(invalid(format!("unsupported update variant: {other:?}"))),
            };
        }

        let buf = encode_state(&st)?;
        Ok(UpdateModification::valid(State::from(buf)))
    }

    fn summarize_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
    ) -> Result<StateSummary<'static>, ContractError> {
        let st = decode_state(&state)?;
        let mut sum = Vec::new();
        for (vk, c) in &st.claims {
            sum.extend_from_slice(vk);
            sum.extend_from_slice(&(c.name.len() as u8).to_le_bytes());
            sum.extend_from_slice(c.name.as_bytes());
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
