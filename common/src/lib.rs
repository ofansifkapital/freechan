//! What the contracts and all clients must agree on, byte for byte.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::BTreeMap};

pub mod v2;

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

/// Checks credentials. It remembers those it has checked, because a member has one for all
/// their posts, and a signature takes long to check.
pub struct Issuer {
    key: VerifyingKey,
    admitted: RefCell<BTreeMap<[u8; 32], SkeletonKeyCredential>>,
}

impl Issuer {
    /// Checks that the issuer admitted this member.
    pub fn check(
        &self,
        credential: &SkeletonKeyCredential,
        member: &[u8; 32],
    ) -> Result<(), String> {
        if self.admitted.borrow().get(member) == Some(credential) {
            return Ok(());
        }
        credential.verify(&self.key, member)?;
        let mut admitted = self.admitted.borrow_mut();
        admitted.insert(*member, credential.clone());
        Ok(())
    }
}

/// The admin and the issuer, from the settings of a box.
pub fn authorities(
    admin: &[u8; 32],
    issuer: &IssuerCert,
) -> Result<(VerifyingKey, Issuer), String> {
    let admin = VerifyingKey::from_bytes(admin).map_err(|e| format!("bad admin key: {e}"))?;
    let issuer = Issuer {
        key: issuer.verify(&admin)?,
        admitted: RefCell::default(),
    };
    Ok((admin, issuer))
}

impl SkeletonKeyCredential {
    pub fn author_bytes(&self) -> Option<[u8; 32]> {
        let author = self.body.lines().find_map(|l| l.strip_prefix("Author: "))?;
        let bytes = base64_engine_decode(author.trim())?;
        bytes.try_into().ok()
    }

    /// Since when the member has this key, in seconds. The issuer signed this.
    pub fn since(&self) -> Option<i64> {
        since(&self.body)
    }

    fn verify(&self, issuer: &VerifyingKey, member: &[u8; 32]) -> Result<(), String> {
        issuer
            .verify_strict(
                self.body.as_bytes(),
                &decode_signature(&self.signature_b64)?,
            )
            .map_err(|e| format!("the issuer did not sign this credential: {e}"))?;
        if self.author_bytes() != Some(*member) {
            return Err("the credential belongs to another member".into());
        }
        Ok(())
    }
}

impl IssuerCert {
    pub fn issuer_bytes(&self) -> Option<[u8; 32]> {
        let issuer = self.body.lines().find_map(|l| l.strip_prefix("Issuer: "))?;
        let bytes = base64_engine_decode(issuer.trim())?;
        bytes.try_into().ok()
    }

    /// Since when the issuer has this certificate, in seconds.
    pub fn since(&self) -> Option<i64> {
        since(&self.body)
    }

    /// Checks that the admin certified the issuer, and returns the key of the issuer.
    fn verify(&self, admin: &VerifyingKey) -> Result<VerifyingKey, String> {
        admin
            .verify_strict(
                self.body.as_bytes(),
                &decode_signature(&self.signature_b64)?,
            )
            .map_err(|e| format!("the admin did not sign this issuer certificate: {e}"))?;
        let issuer = self.issuer_bytes().ok_or("issuer certificate has no key")?;
        VerifyingKey::from_bytes(&issuer).map_err(|e| format!("bad issuer key: {e}"))
    }
}

fn since(body: &str) -> Option<i64> {
    let since = body.lines().find_map(|l| l.strip_prefix("Timestamp: "))?;
    since.trim().parse().ok()
}

/// Refuses spaces around the signature: nobody signed them, so anyone could add megabytes.
fn decode_signature(b64: &str) -> Result<Signature, String> {
    let bytes = base64_engine_decode(b64).ok_or("signature is not base64")?;
    Signature::from_slice(&bytes).map_err(|e| format!("bad signature: {e}"))
}

fn base64_engine_decode(s: &str) -> Option<Vec<u8>> {
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    B64.decode(s).ok()
}
