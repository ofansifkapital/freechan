//! Checks that a member's credential was signed by the issuer, and the issuer by
//! the admin.

use freechan_common::{IssuerCert, SkeletonKeyCredential};
use freenet_stdlib::prelude::*;

fn verify_issuer_cert(
    cert: &IssuerCert,
    root: &ed25519_dalek::VerifyingKey,
) -> Result<ed25519_dalek::VerifyingKey, ContractError> {
    let issuer_bytes = cert
        .issuer_bytes()
        .ok_or_else(|| ContractError::Other("issuer cert missing valid Issuer field".into()))?;
    let issuer = ed25519_dalek::VerifyingKey::from_bytes(&issuer_bytes)
        .map_err(|e| ContractError::Other(format!("issuer cert bad pubkey: {e}")))?;
    let sig = decode_signature(&cert.signature_b64)?;
    root.verify_strict(cert.body.as_bytes(), &sig)
        .map_err(|e| ContractError::Other(format!("issuer cert root signature: {e}")))?;
    Ok(issuer)
}

fn decode_signature(b64: &str) -> Result<ed25519_dalek::Signature, ContractError> {
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    let bytes = B64
        .decode(b64.trim())
        .map_err(|e| ContractError::Other(format!("credential sig decode: {e}")))?;
    ed25519_dalek::Signature::from_slice(&bytes)
        .map_err(|e| ContractError::Other(format!("credential sig parse: {e}")))
}

fn credential_verifies(cred: &SkeletonKeyCredential, issuer: &ed25519_dalek::VerifyingKey) -> bool {
    let Ok(sig) = decode_signature(&cred.signature_b64) else {
        return false;
    };
    issuer.verify_strict(cred.body.as_bytes(), &sig).is_ok()
}

pub fn check_credential_against(
    cred: &SkeletonKeyCredential,
    genesis_cert: &IssuerCert,
    admin: &ed25519_dalek::VerifyingKey,
) -> Result<(), ContractError> {
    let issuer = verify_issuer_cert(genesis_cert, admin)?;
    if credential_verifies(cred, &issuer) {
        Ok(())
    } else {
        Err(ContractError::Other(
            "credential not admitted: no certified issuer signed it".into(),
        ))
    }
}
