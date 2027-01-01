//! A member's SkeletonKey: their secret key as OpenSSH writes it, and below it the certificate
//! that they got from an issuer. As a text, it is what "Export ID" gives and "Import ID" takes.

use crate::{name, Board, Id};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ed25519_dalek::{Signer as _, SigningKey};
use freechan_common::v2::{Ballot, Line, PostV2, SigningBodyV2, POST_NAMESPACE};
use freechan_common::{on_board, ssh::blob, ssh::envelope, Admin, Certificate, Credential, Sig};
use futures::FutureExt;
use ssh_key::private::{Ed25519Keypair, Ed25519PrivateKey, KeypairData, PrivateKey};
use ssh_key::{public::Ed25519PublicKey, LineEnding};
use std::{collections::BTreeMap, future::Future};

const START: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
const END: &str = "-----END OPENSSH PRIVATE KEY-----";
const CERTIFICATE: &str = "ssh-ed25519-cert-v01@openssh.com";
/// Characters of a certificate. All of ours have the same length.
const LENGTH: usize = 424;
const DAMAGED: &str = "The certificate of this SkeletonKey is damaged, or not made for freechan.";

/// A member without the secret: what a client needs to know while something else keeps the key.
#[derive(Clone, Debug, PartialEq)]
pub struct Pass {
    pub member: Id,
    /// The public key of the admin.
    pub board: Id,
    pub issuer: Id,
    pub credential: Credential,
}

impl Pass {
    /// Checks that this board admits the member of this certificate, as OpenSSH writes it. The errors
    /// are for the member to read.
    pub fn read(certificate: &[u8], board: &Board) -> Result<Self, String> {
        let (certificate, issuer, member) = Certificate::read(certificate).ok_or(DAMAGED)?;
        let approved = board.issuers.iter().find(|known| known.key == issuer);
        let approved = approved.ok_or("This SkeletonKey is for another board.")?;
        Admin::new(&board.admin).check_issuer(approved)?;
        let genuine = certificate.check(&issuer, &member);
        genuine.map_err(|_| "The certificate of this SkeletonKey is damaged.")?;
        Ok(Self {
            member,
            board: board.admin,
            issuer,
            credential: Credential {
                approval: approved.approval.clone(),
                certificate,
            },
        })
    }

    /// The certificate as `read` takes it.
    pub fn certificate(&self) -> Vec<u8> {
        let certificate = &self.credential.certificate;
        certificate.to_bytes(&self.issuer, &self.member)
    }
}

/// Writes in the name of a member: with the key itself, or by asking what keeps it.
#[allow(async_fn_in_trait)]
pub trait Signer {
    fn pass(&self) -> Pass;

    /// As `ssh-keygen -Y sign -n <namespace>`.
    async fn sign_bytes(&self, namespace: &str, message: Vec<u8>) -> Result<Sig, String>;

    /// Signs a post or a ballot, whose bytes these are.
    async fn sign_body(&self, namespace: &str, body: &[u8]) -> Result<Sig, String> {
        let pass = self.pass();
        let message = on_board(&pass.board, &pass.credential, body);
        self.sign_bytes(namespace, message).await
    }

    async fn sign_post(&self, body: SigningBodyV2) -> Result<PostV2, String> {
        let pass = self.pass();
        let body = SigningBodyV2 {
            issuer: pass.issuer,
            author: pass.member,
            ..body
        };
        Ok(PostV2 {
            signature: self
                .sign_body(POST_NAMESPACE, &body.signing_bytes())
                .await?,
            credential: pass.credential,
            body,
        })
    }

    /// Signs a ballot for a thread, or for the reputation box if that is `None`.
    async fn sign_ballot<L: Line>(
        &self,
        thread: Option<&Id>,
        lines: BTreeMap<Id, L>,
        ts: i64,
    ) -> Result<Ballot<L>, String> {
        let pass = self.pass();
        let mut ballot = Ballot {
            issuer: pass.issuer,
            voter: pass.member,
            lines,
            ts,
            signature: Sig::new([0; 64]),
            credential: pass.credential,
        };
        let body = ballot.signing_bytes(thread);
        ballot.signature = self.sign_body(L::NAMESPACE, &body).await?;
        Ok(ballot)
    }
}

impl Signer for Member {
    fn pass(&self) -> Pass {
        Pass {
            member: self.id(),
            board: self.board,
            issuer: self.issuer,
            credential: self.credential.clone(),
        }
    }

    async fn sign_bytes(&self, namespace: &str, message: Vec<u8>) -> Result<Sig, String> {
        Ok(self
            .key
            .sign(&envelope(namespace, &message))
            .to_bytes()
            .into())
    }
}

/// With the key at hand, nothing has to wait.
fn at_once<T>(signed: impl Future<Output = Result<T, String>>) -> T {
    let signed = signed.now_or_never().and_then(Result::ok);
    signed.expect("a key at hand signs at once")
}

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
        public(&self.key)
    }

    pub fn sign(&self, namespace: &str, body: &[u8]) -> Sig {
        at_once(self.sign_body(namespace, body))
    }

    pub fn write(&self, body: SigningBodyV2) -> PostV2 {
        at_once(self.sign_post(body))
    }

    pub fn ballot<L: Line>(
        &self,
        thread: Option<&Id>,
        lines: BTreeMap<Id, L>,
        ts: i64,
    ) -> Ballot<L> {
        at_once(self.sign_ballot(thread, lines, ts))
    }

    /// Reads a SkeletonKey, and checks that this board admits it. The errors are for the
    /// member to read.
    pub fn read(text: &str, board: &Board) -> Result<Self, String> {
        let after = text.split_once(START).map(|(_, after)| after);
        let Some((secret, _)) = after.and_then(|after| after.split_once(END)) else {
            return Err(format!(
                "This is not a complete SkeletonKey. It starts with {START}."
            ));
        };
        let key = read_secret(secret)?;
        let certificate = read_certificate(text, &public(&key), board)?;
        Self::new(&key.to_bytes().into(), Pass::read(&certificate, board)?)
    }

    pub(crate) fn new(secret: &Id, pass: Pass) -> Result<Self, String> {
        let key = SigningKey::from_bytes(secret);
        if key.verifying_key().to_bytes() != pass.member[..] {
            return Err("The certificate below this key belongs to another key.".into());
        }
        Ok(Self {
            key,
            board: pass.board,
            issuer: pass.issuer,
            credential: pass.credential,
        })
    }

    /// The whole SkeletonKey, with the secret.
    pub fn export(&self) -> String {
        let certificate = &self.credential.certificate;
        secret_text(&self.key) + &certificate_text(certificate, &self.issuer, &self.id())
    }
}

/// From the random numbers of the system, or of the browser.
pub fn new_key() -> SigningKey {
    let mut secret = [0; 32];
    getrandom::getrandom(&mut secret).expect("random numbers");
    SigningKey::from_bytes(&secret)
}

pub fn public(key: &SigningKey) -> Id {
    key.verifying_key().to_bytes().into()
}

/// The upper part of a SkeletonKey: the secret key as `ssh-keygen` writes it.
pub fn secret_text(key: &SigningKey) -> String {
    let pair = KeypairData::from(Ed25519Keypair {
        public: Ed25519PublicKey(public(key).into_array()),
        private: Ed25519PrivateKey::from_bytes(key.as_bytes()),
    });
    let secret = PrivateKey::new(pair, "freechan").and_then(|key| key.to_openssh(LineEnding::LF));
    let secret = secret.expect("an Ed25519 key can always be written");
    secret.to_string()
}

/// A public key as in the files of `ssh-keygen`: `ssh-ed25519 AAAA... comment`.
pub fn public_text(key: &Id, comment: &str) -> String {
    let key = B64.encode(blob(&key[..]));
    format!("ssh-ed25519 {key} {comment}\n")
}

/// Mail may break long lines, and add spaces, empty lines, and `>` before each line. Chat programs may add
/// characters that nobody sees.
fn unfold(text: &str) -> String {
    let added = |c: char| c.is_whitespace() || c == '>' || !c.is_ascii();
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
    let secret = SigningKey::from_bytes(&pair.private.to_bytes());
    // Both halves are in the text.
    let whole = public(&secret)[..] == pair.public.0;
    whole.then_some(secret).ok_or(DAMAGED.into())
}

/// The lower part of a SkeletonKey: the certificate as `ssh-keygen` writes it, on one line, in a
/// frame of our own. OpenSSH allows one below a secret key, but not above it.
pub fn certificate_text(certificate: &Certificate, issuer: &Id, member: &Id) -> String {
    const TITLE: &str = "SKELETONKEY CERTIFICATE-----";
    let bytes = B64.encode(certificate.to_bytes(issuer, member));
    let name = name(member);
    format!("-----BEGIN {TITLE}\n{CERTIFICATE} {bytes} {name}\n-----END {TITLE}\n")
}

/// Finds the bytes of the last certificate in a text. Without one, this member needs one.
fn read_certificate(text: &str, member: &Id, board: &Board) -> Result<Vec<u8>, String> {
    let (_, after) = text.rsplit_once(CERTIFICATE).ok_or_else(|| {
        let to = match &board.room {
            Some(room) => format!("open {room} and send this line there"),
            None => "send this line to the admin of this board".into(),
        };
        let line = board.request(member);
        format!("The certificate is missing. It starts with {CERTIFICATE}. If you have it, add it below your secret key. If not, {to}: {line}")
    })?;
    // A comment can follow.
    let certificate: String = unfold(after).chars().take(LENGTH).collect();
    B64.decode(certificate).map_err(|_| DAMAGED.into())
}
