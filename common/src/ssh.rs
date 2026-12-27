//! The signatures and certificates of OpenSSH. Most of their bytes are always the same, so a box
//! stores only the others, and builds the rest again to check them.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_bytes::ByteArray;
use sha2::{Digest, Sha512};

/// A public key, or the hash that names a post.
pub type Id = ByteArray<32>;
pub type Sig = ByteArray<64>;

const DAY: i64 = 86400;

/// With its length, as SSH writes everything.
fn put(out: &mut Vec<u8>, part: &[u8]) {
    out.extend((part.len() as u32).to_be_bytes());
    out.extend(part);
}

/// Several parts, each with its length.
pub fn all(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    parts.iter().for_each(|part| put(&mut out, part));
    out
}

/// A public key as SSH writes it. A signature looks the same.
pub fn blob(key_or_signature: &[u8]) -> Vec<u8> {
    all(&[b"ssh-ed25519", key_or_signature])
}

/// What `ssh-keygen -Y sign -n <namespace>` signs. A signature for one namespace is worth nothing
/// in another.
pub fn envelope(namespace: &str, message: &[u8]) -> Vec<u8> {
    let hash = Sha512::digest(message);
    let parts = all(&[namespace.as_bytes(), b"", b"sha512", &hash]);
    [b"SSHSIG", &parts[..]].concat()
}

pub fn check(signer: &Id, signed: &[u8], signature: &Sig) -> Result<(), String> {
    let key = VerifyingKey::from_bytes(signer).map_err(|e| format!("bad key: {e}"))?;
    key.verify_strict(signed, &Signature::from_bytes(signature))
        .map_err(|e| format!("invalid signature: {e}"))
}

/// Proves that an issuer admitted a member. Its other fields are always the same.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Certificate {
    /// Random.
    pub nonce: Id,
    /// The start of a day in UTC, in seconds.
    pub since: i64,
    pub signature: Sig,
}

impl Certificate {
    /// What the issuer signs.
    pub fn signing_bytes(&self, issuer: &Id, member: &Id) -> Vec<u8> {
        const SERIAL: [u8; 8] = [0; 8];
        const FOR_A_USER: [u8; 4] = [0, 0, 0, 1];
        const FOR_EVER: [u8; 8] = [0xff; 8];
        let key = [
            &b"ssh-ed25519-cert-v01@openssh.com"[..],
            &self.nonce[..],
            &member[..],
        ];
        [
            all(&key),
            SERIAL.into(),
            FOR_A_USER.into(),
            all(&[b"freechan", &all(&[b"member"])]),
            self.since.to_be_bytes().into(),
            FOR_EVER.into(),
            // No options, no extensions, and a field that SSH does not use.
            all(&[b"", b"", b"", &blob(&issuer[..])]),
        ]
        .concat()
    }

    pub fn check(&self, issuer: &Id, member: &Id) -> Result<(), String> {
        check_day(self.since)?;
        check(issuer, &self.signing_bytes(issuer, member), &self.signature)
            .map_err(|e| format!("the issuer did not sign this certificate: {e}"))
    }

    /// The whole certificate, as `ssh-keygen` writes it.
    pub fn to_bytes(&self, issuer: &Id, member: &Id) -> Vec<u8> {
        let signature = all(&[&blob(&self.signature[..])]);
        [self.signing_bytes(issuer, member), signature].concat()
    }

    /// A certificate with its issuer and its member. `None` if any other field is not as ours.
    pub fn read(bytes: &[u8]) -> Option<(Self, Id, Id)> {
        fn at<const N: usize>(bytes: &[u8], from: usize) -> Option<ByteArray<N>> {
            let part: [u8; N] = bytes.get(from..from + N)?.try_into().ok()?;
            Some(part.into())
        }
        let since = i64::from_be_bytes(at::<8>(bytes, 146)?.into_array());
        let certificate = Self {
            nonce: at(bytes, 40)?,
            since,
            signature: at(bytes, 252)?,
        };
        let (issuer, member) = (at(bytes, 197)?, at(bytes, 76)?);
        (certificate.to_bytes(&issuer, &member) == bytes).then_some((certificate, issuer, member))
    }
}

pub fn check_day(time: i64) -> Result<(), String> {
    let midnight = time >= 0 && time % DAY == 0;
    midnight
        .then_some(())
        .ok_or("this day does not start at midnight in UTC".into())
}

/// The start of the day of this time, in UTC.
pub fn midnight(time: i64) -> i64 {
    time - time.rem_euclid(DAY)
}
