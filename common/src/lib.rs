//! What the contracts and all clients must agree on, byte for byte.

use serde::{Deserialize, Serialize};
use std::{cell::RefCell, collections::BTreeSet};

pub mod ssh;
pub mod v2;

pub use ssh::{Certificate, Id, Sig};

/// Bans, tags, and everything else that the admin signs.
pub trait ByAdmin {
    const NAMESPACE: &'static str;
    fn signing_bytes(&self) -> Vec<u8>;
    fn signature(&self) -> &Sig;
    fn set_signature(&mut self, signature: Sig);
}

/// Allows an issuer to admit members.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Approval {
    /// The start of a day in UTC, in seconds.
    pub since: i64,
    pub signature: Sig,
}

/// An issuer that the admin approved.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Issuer {
    pub key: Id,
    pub approval: Approval,
}

impl ByAdmin for Issuer {
    const NAMESPACE: &'static str = "freechan-issuer";

    fn signing_bytes(&self) -> Vec<u8> {
        [&self.key[..], &self.approval.since.to_le_bytes()].concat()
    }

    fn signature(&self) -> &Sig {
        &self.approval.signature
    }

    fn set_signature(&mut self, signature: Sig) {
        self.approval.signature = signature;
    }
}

/// Proves that somebody is a member. Every post and vote carries one.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Credential {
    pub approval: Approval,
    pub certificate: Certificate,
}

impl Credential {
    /// Since when the member has their key, in seconds. A thief of an issuer key can write any day
    /// into a certificate, but none before the approval counts.
    pub fn since(&self) -> i64 {
        self.certificate.since.max(self.approval.since)
    }
}

/// What a member signs: `body` starts with their issuer and their own key. The board comes first,
/// so that a post is worth nothing on another board with the same issuer. Then the whole
/// credential, so that nobody can put another one on the post, not even a thief of the issuer key.
pub fn on_board(admin: &Id, credential: &Credential, body: &[u8]) -> Vec<u8> {
    let Credential {
        approval,
        certificate,
    } = credential;
    [
        &admin[..],
        &approval.since.to_le_bytes(),
        &approval.signature[..],
        &certificate.nonce[..],
        &certificate.since.to_le_bytes(),
        &certificate.signature[..],
        body,
    ]
    .concat()
}

/// Checks the signatures of one board. It remembers the approvals and certificates that it has
/// checked, because a member has the same ones in all their posts, and a check takes long.
pub struct Admin {
    key: Id,
    approved: RefCell<BTreeSet<Issuer>>,
    admitted: RefCell<BTreeSet<(Id, Id, Certificate)>>,
}

impl Admin {
    pub fn new(key: &Id) -> Self {
        Self {
            key: *key,
            approved: RefCell::default(),
            admitted: RefCell::default(),
        }
    }

    /// Checks that the admin signed this.
    pub fn check<R: ByAdmin>(&self, record: &R) -> Result<(), String> {
        let signed = ssh::envelope(R::NAMESPACE, &record.signing_bytes());
        ssh::check(&self.key, &signed, record.signature())
            .map_err(|e| format!("not signed by the admin for {}: {e}", R::NAMESPACE))
    }

    pub fn check_issuer(&self, issuer: &Issuer) -> Result<(), String> {
        if self.approved.borrow().contains(issuer) {
            return Ok(());
        }
        ssh::check_day(issuer.approval.since)?;
        self.check(issuer)?;
        self.approved.borrow_mut().insert(issuer.clone());
        Ok(())
    }

    /// Checks that this member of the board signed `body`.
    pub fn check_member(
        &self,
        namespace: &str,
        (issuer, member): (&Id, &Id),
        body: &[u8],
        signature: &Sig,
        credential: &Credential,
    ) -> Result<(), String> {
        let signed = ssh::envelope(namespace, &on_board(&self.key, credential, body));
        ssh::check(member, &signed, signature)?;
        self.check_issuer(&Issuer {
            key: *issuer,
            approval: credential.approval.clone(),
        })?;
        let admitted = (*issuer, *member, credential.certificate.clone());
        if !self.admitted.borrow().contains(&admitted) {
            credential.certificate.check(issuer, member)?;
            self.admitted.borrow_mut().insert(admitted);
        }
        Ok(())
    }
}
