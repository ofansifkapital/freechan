//! Making keys and signed records.

pub mod agent;
pub mod testing;
pub mod words;

use ed25519_dalek::{Signer, SigningKey};
use freechan_client::Member;
use freechan_common::{ssh::envelope, v2::*, *};
use freenet_stdlib::prelude::*;
use serde::Serialize;
use std::process::ExitCode;

/// Ends a program, and says what went wrong.
pub fn end(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

/// In seconds.
pub fn now() -> i64 {
    let past = std::time::UNIX_EPOCH.elapsed();
    past.expect("a clock after 1970").as_secs() as i64
}

/// From the random numbers of the system.
pub fn new_key() -> SigningKey {
    SigningKey::generate(&mut rand_core::OsRng)
}

pub fn public(key: &SigningKey) -> Id {
    key.verifying_key().to_bytes().into()
}

/// Until the signature is known.
pub const UNSIGNED: Sig = Sig::new([0; 64]);

/// A key that signs: in an agent, or for tests in memory.
pub trait Signs {
    /// Its public half.
    fn id(&self) -> Id;
    /// Signs exactly these bytes.
    fn sign_bytes(&self, bytes: &[u8]) -> Result<Sig, String>;
}

impl Signs for SigningKey {
    fn id(&self) -> Id {
        public(self)
    }

    fn sign_bytes(&self, bytes: &[u8]) -> Result<Sig, String> {
        Ok(self.sign(bytes).to_bytes().into())
    }
}

pub fn by_admin<R: ByAdmin>(admin: &impl Signs, mut record: R) -> Result<R, String> {
    let signed = envelope(R::NAMESPACE, &record.signing_bytes());
    record.set_signature(admin.sign_bytes(&signed)?);
    Ok(record)
}

/// The issuer admits a member since this day.
pub fn certify(
    issuer: &impl Signs,
    member: &Id,
    since: i64,
    nonce: Id,
) -> Result<Certificate, String> {
    let mut certificate = Certificate {
        nonce,
        since,
        signature: UNSIGNED,
    };
    let signed = certificate.signing_bytes(&issuer.id(), member);
    certificate.signature = issuer.sign_bytes(&signed)?;
    Ok(certificate)
}

// The rest is for tests and test boards.

fn signed<R: ByAdmin>(admin: &impl Signs, record: R) -> R {
    by_admin(admin, record).expect("the key signs")
}

pub fn approve(admin: &impl Signs, issuer: Id, since: i64) -> Issuer {
    let approval = Approval {
        since,
        signature: UNSIGNED,
    };
    signed(
        admin,
        Issuer {
            key: issuer,
            approval,
        },
    )
}

/// A member with a certificate that is always the same.
pub fn admit(
    board: Id,
    issuer: &impl Signs,
    approval: &Approval,
    key: SigningKey,
    since: i64,
) -> Member {
    let certificate = certify(issuer, &public(&key), since, Id::default());
    Member {
        key,
        board,
        issuer: issuer.id(),
        credential: Credential {
            approval: approval.clone(),
            certificate: certificate.expect("the key signs"),
        },
    }
}

pub fn vote(by: &Member, target: VoteTarget, approve: bool, ts: i64) -> VoteRecord {
    let mut vote = VoteRecord {
        issuer: by.issuer,
        voter: by.id(),
        target,
        approve,
        ts,
        signature: UNSIGNED,
        credential: by.credential.clone(),
    };
    vote.signature = by.sign(VOTE_NAMESPACE, &vote.signing_bytes());
    vote
}

pub fn ban(admin: &impl Signs, key: Id, timestamp: i64, reason: &str) -> BanRecord {
    ban_issuer(admin, key, &[], timestamp, reason)
}

pub fn ban_issuer(
    admin: &impl Signs,
    key: Id,
    keep: &[Id],
    timestamp: i64,
    reason: &str,
) -> BanRecord {
    let ban = BanRecord {
        key,
        keep: keep.iter().copied().collect(),
        timestamp,
        reason: reason.into(),
        signature: UNSIGNED,
    };
    signed(admin, ban)
}

pub fn hide(admin: &impl Signs, post_id: Id, timestamp: i64, reason: &str) -> TombstoneRecordV2 {
    let hidden = TombstoneRecordV2 {
        post_id,
        timestamp,
        reason: reason.into(),
        signature: UNSIGNED,
    };
    signed(admin, hidden)
}

/// Closes a thread, and keeps only these replies.
pub fn close(admin: &impl Signs, thread_id: &Id, timestamp: i64, kept: &[Id]) -> CloseRecord {
    let closed = CloseRecord {
        thread_id: *thread_id,
        kept: kept.iter().copied().collect(),
        timestamp,
        signature: UNSIGNED,
    };
    signed(admin, closed)
}

pub fn tag_list(admin: &impl Signs, timestamp: i64, tags: &[&str]) -> TagList {
    let list = TagList {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        timestamp,
        signature: UNSIGNED,
    };
    signed(admin, list)
}

/// Runs the rules of a contract here, on a new box and these changes.
pub fn apply<C: ContractInterface>(
    params: &impl Serialize,
    changes: Vec<DeltaPayload>,
) -> Result<Vec<u8>, String> {
    let changes = changes
        .into_iter()
        .map(|payload| UpdateData::Delta(DeltaEnvelope { payload }.encode().into()));
    C::update_state(
        Parameters::from(pack(params)),
        State::from(vec![]),
        changes.collect(),
    )
    .map_err(|e| e.to_string())?
    .new_state
    .map(|s| s.into_bytes())
    .ok_or("the contract needs another one first".into())
}
