//! A member's SkeletonKey: the secret key, and the proof that the issuer admitted it. As a
//! text, it is what "Export ID" gives and "Import ID" takes.

use crate::{Board, Id};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ed25519_dalek::{SigningKey, VerifyingKey};
use freechan_common::SkeletonKeyCredential;
use std::fmt::{self, Display};

const START: &str = "-----BEGIN SKELETONKEY-----";
const SIGNATURE: &str = "-----BEGIN SKELETONKEY SIGNATURE-----";
const END: &str = "-----END SKELETONKEY SIGNATURE-----";
/// The line with the secret. The issuer does not sign it.
const SECRET: &str = "Seed: ";

/// Has no `Debug`, so that the secret cannot end up in a message by accident.
#[derive(Clone, PartialEq)]
pub struct Member {
    pub key: SigningKey,
    pub credential: SkeletonKeyCredential,
}

impl Member {
    pub fn id(&self) -> Id {
        self.key.verifying_key().to_bytes()
    }

    /// Reads a SkeletonKey, and checks that this board admits it. The errors are for the
    /// member to read.
    pub fn read(text: &str, board: &Board) -> Result<Self, String> {
        let between = |from: &str, to: &str| text.split_once(from)?.1.split_once(to).map(|t| t.0);
        let (Some(fields), Some(signature)) = (between(START, SIGNATURE), between(SIGNATURE, END))
        else {
            return Err(format!(
                "This is not a complete SkeletonKey. It starts with {START} and ends with {END}."
            ));
        };
        // Mail and editors may add spaces and empty lines, which nobody signed.
        let lines = || {
            fields
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
        };
        let secret = lines().find_map(|line| line.strip_prefix(SECRET));
        let secret = secret.ok_or("The secret part of this SkeletonKey is missing.")?;
        let secret: Option<[u8; 32]> = B64.decode(secret).ok().and_then(|s| s.try_into().ok());
        let member = Self {
            key: SigningKey::from_bytes(&secret.ok_or("The secret part is damaged.")?),
            credential: SkeletonKeyCredential {
                body: lines()
                    .filter(|line| !line.starts_with(SECRET))
                    .map(|line| format!("{line}\n"))
                    .collect(),
                signature_b64: signature.split_whitespace().collect(),
            },
        };
        let admin = VerifyingKey::from_bytes(&board.admin).map_err(|e| e.to_string())?;
        let issuer = board.issuer.verify(&admin)?;
        match member.credential.verify(&issuer, &member.id()) {
            Ok(()) => Ok(member),
            Err(_) => Err("This SkeletonKey is damaged, or it is for another board.".into()),
        }
    }
}

/// The whole SkeletonKey, with the secret.
impl Display for Member {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let secret = B64.encode(self.key.to_bytes());
        let SkeletonKeyCredential {
            body,
            signature_b64,
        } = &self.credential;
        write!(
            f,
            "{START}\n{body}{SECRET}{secret}\n{SIGNATURE}\n{signature_b64}\n{END}\n"
        )
    }
}
