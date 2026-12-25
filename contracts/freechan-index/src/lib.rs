//! The front page of a board, or the page of one tag. The settings say which.

pub mod defs;
pub mod state;

pub use defs::{
    tag_body, valid_tag, AddTag, BumpBanEpoch, DeltaWrap, IndexParams, IndexState, ModeDelta,
    ModeState, RemoveTag, TagState, ThreadDescriptor, ThreadEntry, MAX_EXCERPT_LEN, MAX_TAGS,
    MAX_TITLE_LEN, REGISTRY_CAP, TAG_NOTICE_WINDOW, TAG_THREADS_CAP, WINDOW_SIZE,
};
use freenet_stdlib::prelude::*;

fn invalid(msg: String) -> ContractError {
    ContractError::Other(format!("freechan-index: {msg}"))
}

fn decode_state(bytes: &[u8]) -> Result<ModeState, ContractError> {
    ciborium::de::from_reader(bytes).map_err(|e| invalid(format!("state CBOR: {e}")))
}

fn encode_state(st: &ModeState) -> Result<Vec<u8>, ContractError> {
    let mut buf = Vec::new();
    ciborium::ser::into_writer(st, &mut buf).map_err(|e| invalid(format!("state CBOR: {e}")))?;
    Ok(buf)
}

pub struct IndexContract;

#[contract]
impl ContractInterface for IndexContract {
    fn validate_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
        _related: RelatedContracts<'static>,
    ) -> Result<ValidateResult, ContractError> {
        if state.as_ref().is_empty() {
            return Ok(ValidateResult::Valid);
        }
        let st = decode_state(state.as_ref())?;
        match st {
            ModeState::Index(idx) => {
                if idx.registry.len() > REGISTRY_CAP {
                    return Err(invalid("registry over hard cap".to_string()));
                }
                for d in &idx.registry {
                    if d.title.is_empty() || d.tags.len() > MAX_TAGS {
                        return Err(invalid("invalid descriptor".to_string()));
                    }
                }
                for id in idx.threads.keys() {
                    if !idx.registry.iter().any(|d| d.thread_id == *id) {
                        return Err(invalid("windowed thread missing from registry".to_string()));
                    }
                }
                Ok(ValidateResult::Valid)
            }
            ModeState::Tag(tag) => {
                if tag.threads.len() > TAG_THREADS_CAP {
                    return Err(invalid("tag threads over cap".to_string()));
                }
                for v in tag.notices.values() {
                    if v.len() > TAG_NOTICE_WINDOW {
                        return Err(invalid("notice window over cap".to_string()));
                    }
                }
                Ok(ValidateResult::Valid)
            }
        }
    }

    fn update_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        data: Vec<UpdateData<'static>>,
    ) -> Result<UpdateModification<'static>, ContractError> {
        let params: IndexParams = ciborium::de::from_reader(parameters.as_ref())
            .map_err(|e| invalid(format!("params CBOR: {e}")))?;
        let mut st: ModeState = if state.as_ref().is_empty() {
            if params.tag.is_some() {
                ModeState::Tag(TagState::default())
            } else {
                ModeState::Index(IndexState::default())
            }
        } else {
            decode_state(state.as_ref())?
        };
        let admin = ed25519_dalek::VerifyingKey::from_bytes(&params.admin_pubkey)
            .map_err(|e| invalid(format!("bad admin key: {e}")))?;

        for update in data {
            let bytes: Vec<u8> = match update {
                UpdateData::Delta(d) => d.as_ref().to_vec(),
                UpdateData::State(s) => s.as_ref().to_vec(),
                other => return Err(invalid(format!("unsupported update variant: {other:?}"))),
            };
            // Freenet passes the empty contents of a new box through here.
            if bytes.is_empty() {
                continue;
            }
            let as_peer: Result<ModeState, _> = ciborium::de::from_reader(&bytes[..]);
            if let Ok(peer) = as_peer {
                defs::merge_peer(&mut st, peer).map_err(invalid)?;
                continue;
            }
            let wrap: DeltaWrap = ciborium::de::from_reader(&bytes[..])
                .map_err(|e| invalid(format!("delta CBOR: {e}")))?;
            defs::apply_wrap(&mut st, &params, &admin, wrap).map_err(invalid)?;
        }

        let buf = encode_state(&st)?;
        Ok(UpdateModification::valid(State::from(buf)))
    }

    fn summarize_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
    ) -> Result<StateSummary<'static>, ContractError> {
        let st = decode_state(state.as_ref())?;
        let sum = match st {
            ModeState::Index(idx) => state::index_summary(&idx),
            ModeState::Tag(tag) => state::tag_summary(&tag),
        };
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
