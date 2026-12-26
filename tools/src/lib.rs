//! Making keys and signed records.

pub mod keys;
pub mod request;
pub mod testing;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ed25519_dalek::{Signature, Signer, SigningKey};
use freechan_client::{Id, Member};
use freechan_common::{v2::*, IssuerCert, SkeletonKeyCredential};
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

pub fn new_key() -> SigningKey {
    SigningKey::generate(&mut rand_core::OsRng)
}

pub fn public(key: &SigningKey) -> [u8; 32] {
    key.verifying_key().to_bytes()
}

fn sign(key: &SigningKey, body: &str) -> String {
    B64.encode(key.sign(body.as_bytes()).to_bytes())
}

/// The admin certifies the issuer.
pub fn certify(admin: &SigningKey, issuer: &SigningKey, now: i64) -> IssuerCert {
    let issuer = B64.encode(public(issuer));
    let body = format!("Version: 1\nIssuer: {issuer}\nEpoch: 0\nTimestamp: {now}\n");
    IssuerCert {
        signature_b64: sign(admin, &body),
        body,
    }
}

/// The issuer admits a member.
pub fn admit(issuer: &SigningKey, member: &SigningKey, now: i64) -> SkeletonKeyCredential {
    let author = B64.encode(public(member));
    let body = format!("Version: 1\nAuthor: {author}\nAmount: 0\nTimestamp: {now}\n");
    SkeletonKeyCredential {
        signature_b64: sign(issuer, &body),
        body,
    }
}

/// Until the signature is known.
const UNSIGNED: [u8; 64] = [0; 64];

pub fn vote(by: &Member, target: VoteTarget, approve: bool, ts: i64) -> VoteRecord {
    let mut vote = VoteRecord {
        voter: by.id(),
        target,
        approve,
        ts,
        signature: Signature::from_bytes(&UNSIGNED),
        credential: by.credential.clone(),
    };
    vote.signature = by.key.sign(&vote.signing_bytes());
    vote
}

pub fn ban(admin: &SigningKey, member: Id, timestamp: i64, reason: &str) -> BanRecord {
    let mut ban = BanRecord {
        author: member,
        timestamp,
        reason: reason.into(),
        signature: Signature::from_bytes(&UNSIGNED),
    };
    ban.signature = admin.sign(&ban.signing_bytes());
    ban
}

pub fn hide(admin: &SigningKey, post: Id, timestamp: i64, reason: &str) -> TombstoneRecordV2 {
    let mut hidden = TombstoneRecordV2 {
        post_id: post,
        timestamp,
        reason: reason.into(),
        signature: Signature::from_bytes(&UNSIGNED),
    };
    hidden.signature = admin.sign(&hidden.signing_bytes());
    hidden
}

/// Closes a thread, and keeps only these replies.
pub fn close(admin: &SigningKey, thread: &Id, timestamp: i64, kept: &[Id]) -> CloseRecord {
    let mut closed = CloseRecord {
        kept: kept.iter().copied().collect(),
        timestamp,
        signature: Signature::from_bytes(&UNSIGNED),
    };
    closed.signature = admin.sign(&closed.signing_bytes(thread));
    closed
}

pub fn tag_list(admin: &SigningKey, timestamp: i64, tags: &[&str]) -> TagList {
    let mut list = TagList {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        timestamp,
        signature: Signature::from_bytes(&UNSIGNED),
    };
    list.signature = admin.sign(&list.signing_bytes());
    list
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
