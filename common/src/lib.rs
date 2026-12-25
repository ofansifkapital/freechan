//! What the contracts and all clients must agree on, byte for byte.

use serde::{Deserialize, Serialize};

pub mod v2;

/// In bytes.
pub const MAX_AUTHOR_NAME: usize = 24;

/// In bytes.
pub const MAX_TOMBSTONE_REASON: usize = 256;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Proves that the issuer admitted a member. Every post and vote carries one.
pub struct SkeletonKeyCredential {
    /// Lines of `Field: value`: Version, Author, Amount, Timestamp. Exactly what was signed.
    pub body: String,
    pub signature_b64: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Proves that the admin trusts the issuer key. It is in the settings of the contracts.
pub struct IssuerCert {
    /// Lines of `Field: value`: Version, Issuer, Epoch, Timestamp. Exactly what was signed.
    pub body: String,
    pub signature_b64: String,
}

impl SkeletonKeyCredential {
    pub fn author_bytes(&self) -> Option<[u8; 32]> {
        let author = self.body.lines().find_map(|l| l.strip_prefix("Author: "))?;
        let bytes = base64_engine_decode(author.trim())?;
        bytes.try_into().ok()
    }
}

impl IssuerCert {
    pub fn issuer_bytes(&self) -> Option<[u8; 32]> {
        let issuer = self.body.lines().find_map(|l| l.strip_prefix("Issuer: "))?;
        let bytes = base64_engine_decode(issuer.trim())?;
        bytes.try_into().ok()
    }

    pub fn epoch(&self) -> Option<u64> {
        self.body
            .lines()
            .find_map(|l| l.strip_prefix("Epoch: "))
            .and_then(|v| v.trim().parse().ok())
    }
}

fn base64_engine_decode(s: &str) -> Option<Vec<u8>> {
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    B64.decode(s).ok()
}
