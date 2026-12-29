//! How a change to a box is packed: a version byte, a tag byte, then CBOR.

use serde::{Deserialize, Serialize};

pub const ENVELOPE_VERSION: u8 = 1;

/// Never reuse a number once a board is published. 6 was a single vote.
pub mod tag {
    pub const POST: u8 = 1;
    pub const NOTE: u8 = 2;
    pub const TOMBSTONE: u8 = 3;
    pub const BAN: u8 = 4;
    pub const CLOSE_THREAD: u8 = 5;
    pub const TAGS: u8 = 7;
    pub const BALLOT: u8 = 8;
    pub const OPINIONS: u8 = 9;
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum DeltaPayload {
    Post(crate::v2::PostV2),
    Note(crate::v2::Note),
    Tombstone(crate::v2::TombstoneRecordV2),
    Ban(crate::v2::BanRecord),
    CloseThread(crate::v2::CloseRecord),
    Tags(crate::v2::TagList),
    /// For a thread.
    Ballot(crate::v2::Ballot<bool>),
    /// For the reputation box.
    Opinions(crate::v2::Ballot<crate::v2::Opinion>),
}

impl DeltaPayload {
    pub fn tag(&self) -> u8 {
        match self {
            DeltaPayload::Post(_) => tag::POST,
            DeltaPayload::Note(_) => tag::NOTE,
            DeltaPayload::Tombstone(_) => tag::TOMBSTONE,
            DeltaPayload::Ban(_) => tag::BAN,
            DeltaPayload::CloseThread(_) => tag::CLOSE_THREAD,
            DeltaPayload::Tags(_) => tag::TAGS,
            DeltaPayload::Ballot(_) => tag::BALLOT,
            DeltaPayload::Opinions(_) => tag::OPINIONS,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DeltaEnvelope {
    pub payload: DeltaPayload,
}

impl DeltaEnvelope {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(130);
        out.push(ENVELOPE_VERSION);
        out.push(self.payload.tag());
        ciborium::ser::into_writer(&self.payload, &mut out).expect("infallible CBOR (Vec sink)");
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 2 {
            return Err("envelope too short".into());
        }
        if bytes[0] != ENVELOPE_VERSION {
            return Err(format!(
                "envelope version {} unsupported (this WASM speaks {ENVELOPE_VERSION})",
                bytes[0]
            ));
        }
        let payload: DeltaPayload = ciborium::de::from_reader(&bytes[2..])
            .map_err(|e| format!("CBOR payload error: {e}"))?;
        let expected = payload.tag();
        if bytes[1] != expected {
            return Err(format!(
                "envelope tag {} does not match payload variant tag {expected}",
                bytes[1]
            ));
        }
        Ok(DeltaEnvelope { payload })
    }
}
