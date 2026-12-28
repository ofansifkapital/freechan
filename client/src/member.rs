//! A member's SkeletonKey: their secret key as OpenSSH writes it, and below it the certificate
//! that they got from an issuer. As a text, it is what "Export ID" gives and "Import ID" takes.

use crate::{name, Board, Id};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ed25519_dalek::{Signer, SigningKey};
use freechan_common::v2::{Ballot, Line, PostV2, SigningBodyV2, POST_NAMESPACE};
use freechan_common::{on_board, ssh::envelope, Admin, Certificate, Credential, Sig};
use ssh_key::private::{Ed25519Keypair, Ed25519PrivateKey, KeypairData, PrivateKey};
use ssh_key::{public::Ed25519PublicKey, LineEnding};
use std::collections::BTreeMap;

const START: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
const END: &str = "-----END OPENSSH PRIVATE KEY-----";
const CERTIFICATE: &str = "ssh-ed25519-cert-v01@openssh.com";
/// Characters of a certificate. All of ours have the same length.
const LENGTH: usize = 424;

/// Has no `Debug` or `Display`, so that the secret cannot end up in a message by accident.
#[derive(Clone, PartialEq)]
pub struct Member {
    pub key: SigningKey,
    /// The public key of the admin.
    pub board: Id,
    pub issuer: Id,
    pub credential: Credential,
}

impl Member {
    pub fn id(&self) -> Id {
        self.key.verifying_key().to_bytes().into()
    }

    /// Signs a post or a ballot, whose bytes these are.
    pub fn sign(&self, namespace: &str, body: &[u8]) -> Sig {
        let signed = envelope(namespace, &on_board(&self.board, &self.credential, body));
        self.key.sign(&signed).to_bytes().into()
    }

    /// Signs a post in the name of this member.
    pub fn write(&self, body: SigningBodyV2) -> PostV2 {
        let body = SigningBodyV2 {
            issuer: self.issuer,
            author: self.id(),
            ..body
        };
        PostV2 {
            signature: self.sign(POST_NAMESPACE, &body.signing_bytes()),
            credential: self.credential.clone(),
            body,
        }
    }

    /// Signs a ballot for a thread, or for the reputation box if that is `None`.
    pub fn ballot<L: Line>(
        &self,
        thread: Option<&Id>,
        lines: BTreeMap<Id, L>,
        ts: i64,
    ) -> Ballot<L> {
        let mut ballot = Ballot {
            issuer: self.issuer,
            voter: self.id(),
            lines,
            ts,
            signature: Sig::new([0; 64]),
            credential: self.credential.clone(),
        };
        ballot.signature = self.sign(L::NAMESPACE, &ballot.signing_bytes(thread));
        ballot
    }

    /// Reads a SkeletonKey, and checks that this board admits it. The errors are for the
    /// member to read.
    pub fn read(text: &str, board: &Board) -> Result<Self, String> {
        let after = text.split_once(START).map(|(_, after)| after);
        let Some((secret, below)) = after.and_then(|after| after.split_once(END)) else {
            return Err(format!(
                "This is not a complete SkeletonKey. It starts with {START}."
            ));
        };
        let key = read_secret(secret)?;
        let id: Id = key.verifying_key().to_bytes().into();
        let (certificate, issuer, member) = read_certificate(below)?;
        if member != id {
            return Err("The certificate below this key belongs to another key.".into());
        }
        let approved = board.issuers.iter().find(|known| known.key == issuer);
        let approved = approved.ok_or("This SkeletonKey is for another board.")?;
        Admin::new(&board.admin).check_issuer(approved)?;
        let genuine = certificate.check(&issuer, &id);
        genuine.map_err(|_| "The certificate of this SkeletonKey is damaged.")?;
        Ok(Self {
            key,
            board: board.admin,
            issuer,
            credential: Credential {
                approval: approved.approval.clone(),
                certificate,
            },
        })
    }

    /// The whole SkeletonKey, with the secret.
    pub fn export(&self) -> String {
        let pair = KeypairData::from(Ed25519Keypair {
            public: Ed25519PublicKey(self.id().into_array()),
            private: Ed25519PrivateKey::from_bytes(self.key.as_bytes()),
        });
        let secret =
            PrivateKey::new(pair, "freechan").and_then(|key| key.to_openssh(LineEnding::LF));
        let secret = secret.expect("an Ed25519 key can always be written");
        let certificate = &self.credential.certificate;
        let certificate = certificate_text(certificate, &self.issuer, &self.id());
        format!("{}{certificate}", *secret)
    }
}

/// Mail may break long lines, and add spaces, empty lines, and `>` before each line.
fn unfold(text: &str) -> String {
    let added = |c: char| c.is_whitespace() || c == '>';
    text.replace(added, "")
}

fn read_secret(text: &str) -> Result<SigningKey, String> {
    const DAMAGED: &str = "The secret part of this SkeletonKey is damaged.";
    const OTHER: &str = "This is another kind of key. A SkeletonKey is an Ed25519 key.";
    let bytes = B64.decode(unfold(text)).map_err(|_| DAMAGED)?;
    let ours = bytes.windows(11).any(|part| part == b"ssh-ed25519");
    let key = PrivateKey::from_bytes(&bytes);
    let key = key.map_err(|_| if ours { DAMAGED } else { OTHER })?;
    if key.is_encrypted() {
        return Err("This key has a passphrase. Make a copy of the file, and remove the passphrase from the copy with: ssh-keygen -p -f <copy>".into());
    }
    let pair = key.key_data().ed25519();
    let pair = pair.ok_or(OTHER)?;
    Ok(SigningKey::from_bytes(&pair.private.to_bytes()))
}

/// The lower part of a SkeletonKey: the certificate as `ssh-keygen` writes it, on one line, in a
/// frame of our own. OpenSSH allows one below a secret key, but not above it.
pub fn certificate_text(certificate: &Certificate, issuer: &Id, member: &Id) -> String {
    const TITLE: &str = "SKELETONKEY CERTIFICATE-----";
    let bytes = B64.encode(certificate.to_bytes(issuer, member));
    let name = name(member);
    format!("-----BEGIN {TITLE}\n{CERTIFICATE} {bytes} {name}\n-----END {TITLE}\n")
}

/// Finds a certificate in a text, with its issuer and its member. It checks no signature.
fn read_certificate(text: &str) -> Result<(Certificate, Id, Id), String> {
    let (_, after) = text.split_once(CERTIFICATE).ok_or(format!(
        "The certificate is missing. It belongs below the key, and starts with {CERTIFICATE}."
    ))?;
    // A comment can follow.
    let certificate: String = unfold(after).chars().take(LENGTH).collect();
    let bytes = B64.decode(certificate);
    let read = bytes.ok().and_then(|bytes| Certificate::read(&bytes));
    read.ok_or("The certificate of this SkeletonKey is damaged, or not made for freechan.".into())
}
