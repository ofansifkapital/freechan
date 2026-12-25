//! Holds one image, which can never change. The settings are the hash of the packed
//! image, so nothing else fits at its address.
//!
//! The contents use the packing of Freenet's websites, so that a node can serve the
//! image at `/v1/contract/web/<address>/image.avif`. The contract does not unpack it.
//! The node always serves that name as an image, so a browser does not run it as a
//! program. A client must still check the hash of the image itself, which is in the post.

use byteorder::{BigEndian, ByteOrder};
use freenet_stdlib::prelude::*;

/// Largest packed image. AVIF hardly packs any smaller, so this is the image size too.
pub const MAX_PAYLOAD_SIZE: usize = 4 * 1024 * 1024;

/// Limits on the packing. Freenet's node had the same ones when this was written.
const MAX_METADATA_SIZE: u64 = 1024;
const MAX_WEB_SIZE: u64 = 1024 * 1024 * 100;

pub struct MediaContract;

fn invalid(msg: String) -> ContractError {
    ContractError::Other(format!("media contract: {msg}"))
}

fn validate_bundle<'a>(params: &[u8], state: &'a [u8]) -> Result<&'a [u8], ContractError> {
    if params.len() != 32 {
        return Err(invalid(format!(
            "parameters must be 32-byte BLAKE3 hash, got {} bytes",
            params.len()
        )));
    }
    if state.len() < 17 {
        return Err(invalid(format!(
            "state too small for WebApp framing ({} bytes, minimum 17)",
            state.len()
        )));
    }
    let metadata_len = BigEndian::read_u64(&state[0..8]);
    if metadata_len > MAX_METADATA_SIZE {
        return Err(invalid(format!(
            "metadata length {metadata_len} exceeds the gateway's 1 KiB cap"
        )));
    }
    let metadata_len = metadata_len as usize;
    let after_metadata = 8 + metadata_len;
    if state.len() < after_metadata + 8 {
        return Err(invalid(
            "truncated WebApp framing (no web length)".to_string(),
        ));
    }
    let web_len = BigEndian::read_u64(&state[after_metadata..after_metadata + 8]);
    if web_len > MAX_WEB_SIZE {
        return Err(invalid(format!(
            "web payload {web_len} exceeds the 100 MB framing cap"
        )));
    }
    if web_len > MAX_PAYLOAD_SIZE as u64 {
        return Err(invalid(format!(
            "payload {web_len} exceeds the {}-byte per-image cap",
            MAX_PAYLOAD_SIZE
        )));
    }
    let web_len = web_len as usize;
    let web_start = after_metadata + 8;
    if state.len() != web_start + web_len {
        return Err(invalid(format!(
            "web length mismatch: header says {web_len}, state carries {}",
            state.len() - web_start
        )));
    }
    let web = &state[web_start..];
    let hash = blake3::hash(web);
    if hash.as_bytes() != params {
        return Err(invalid(
            "BLAKE3(payload) does not match parameters — refusing to store bytes under a foreign address"
                .to_string(),
        ));
    }
    Ok(web)
}

#[contract]
impl ContractInterface for MediaContract {
    fn validate_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        _related: RelatedContracts<'static>,
    ) -> Result<ValidateResult, ContractError> {
        if state.as_ref().is_empty() {
            return Ok(ValidateResult::Valid);
        }
        validate_bundle(parameters.as_ref(), state.as_ref())?;
        Ok(ValidateResult::Valid)
    }

    fn update_state(
        parameters: Parameters<'static>,
        state: State<'static>,
        data: Vec<UpdateData<'static>>,
    ) -> Result<UpdateModification<'static>, ContractError> {
        let mut current = state;
        for update in data {
            let incoming: Vec<u8> = match update {
                UpdateData::Delta(d) => d.as_ref().to_vec(),
                UpdateData::State(s) => s.as_ref().to_vec(),
                other => return Err(invalid(format!("unsupported update variant: {other:?}"))),
            };
            if incoming.is_empty() {
                continue;
            }
            let incoming_web = validate_bundle(parameters.as_ref(), &incoming)?;

            if current.as_ref().is_empty() {
                current = State::from(incoming);
                continue;
            }

            // The same image can be packed in slightly different ways, so compare the packed part
            // that the address stands for.
            let current_web = validate_bundle(parameters.as_ref(), current.as_ref())?;
            if current_web == incoming_web {
                continue;
            }
            return Err(invalid(
                "write-once violation: different payload under the same content address (BLAKE3 collision attempt or corruption)"
                    .to_string(),
            ));
        }
        Ok(UpdateModification::valid(current))
    }

    fn summarize_state(
        _parameters: Parameters<'static>,
        state: State<'static>,
    ) -> Result<StateSummary<'static>, ContractError> {
        let have = !state.as_ref().is_empty();
        let mut summary = vec![have as u8];
        summary.extend_from_slice(&(state.as_ref().len() as u64).to_be_bytes());
        Ok(StateSummary::from(summary))
    }

    fn get_state_delta(
        _parameters: Parameters<'static>,
        state: State<'static>,
        summary: StateSummary<'static>,
    ) -> Result<StateDelta<'static>, ContractError> {
        let s = summary.as_ref();
        if s.len() >= 9 && s[0] == 1 {
            let peer_len = BigEndian::read_u64(&s[1..9]) as usize;
            // Same address and size, so the other copy has the image.
            if peer_len == state.as_ref().len() && peer_len > 0 {
                return Ok(StateDelta::from(Vec::new()));
            }
        }
        Ok(StateDelta::from(state.as_ref().to_vec()))
    }
}
