//! How a change to a thread is packed: a version byte, a tag byte, then CBOR.

use serde::{Deserialize, Serialize};

pub const ENVELOPE_VERSION: u8 = 1;

/// Never reuse a number. 8 is free.
pub mod tag {
    pub const POST: u8 = 1;
    pub const QUOTE_ATTESTATION: u8 = 2;
    pub const TOMBSTONE: u8 = 3;
    pub const BAN: u8 = 4;
    pub const CLOSE_THREAD: u8 = 5;
    pub const REGISTER_THREAD: u8 = 6;
    pub const POST_NOTICE: u8 = 7;
    pub const VOTE: u8 = 9;
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum DeltaPayload {
    Post(crate::v2::PostV2),
    QuoteAttestation(QuoteAttestation),
    Tombstone(crate::v2::TombstoneRecordV2),
    Ban(crate::v2::BanRecord),
    /// The signature does not say which thread it is for.
    CloseThread {
        signature: ed25519_dalek::Signature,
    },
    RegisterThread(crate::v2::RegisterThread),
    PostNotice(crate::v2::PostNotice),
    Vote(crate::v2::VoteRecord),
}

impl DeltaPayload {
    pub fn tag(&self) -> u8 {
        match self {
            DeltaPayload::Post(_) => tag::POST,
            DeltaPayload::QuoteAttestation(_) => tag::QUOTE_ATTESTATION,
            DeltaPayload::Tombstone(_) => tag::TOMBSTONE,
            DeltaPayload::Ban(_) => tag::BAN,
            DeltaPayload::CloseThread { .. } => tag::CLOSE_THREAD,
            DeltaPayload::RegisterThread(_) => tag::REGISTER_THREAD,
            DeltaPayload::PostNotice(_) => tag::POST_NOTICE,
            DeltaPayload::Vote(_) => tag::VOTE,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
/// "My post quotes yours", kept in the thread of the quoted post.
pub struct QuoteAttestation {
    pub source_post_id: [u8; 32],
    pub source_thread_id: [u8; 32],
    pub target_post_id: [u8; 32],
    pub author: [u8; 32],
    pub timestamp: i64,
    pub signature: ed25519_dalek::Signature,
}

impl QuoteAttestation {
    pub const DOMAIN: &[u8] = b"freechan:quote:v2:";

    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(16 + 4 * 32 + 8);
        b.extend_from_slice(Self::DOMAIN);
        b.extend_from_slice(&self.source_post_id);
        b.extend_from_slice(&self.source_thread_id);
        b.extend_from_slice(&self.target_post_id);
        b.extend_from_slice(&self.author);
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        b
    }

    pub fn dedup_key(&self) -> ([u8; 32], [u8; 32]) {
        (self.source_post_id, self.target_post_id)
    }

    pub fn verify(&self) -> Result<(), String> {
        let vk = ed25519_dalek::VerifyingKey::from_bytes(&self.author)
            .map_err(|e| format!("bad attestation author key: {e}"))?;
        vk.verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid attestation signature: {e}"))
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
