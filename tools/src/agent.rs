//! The keys of a board. Each secret one is in an `ssh-agent` of its own, perhaps on another
//! computer, and only signs there.

use crate::Signs;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ed25519_dalek::VerifyingKey;
use freechan_common::{ssh, Id, Sig};
use std::{fs, io::Read, io::Write, os::unix::net::UnixStream, path::Path, path::PathBuf};

/// One key in one agent.
pub struct Agent {
    pub key: Id,
    socket: PathBuf,
}

impl Agent {
    /// The key in `<folder>/<name>.pub`, in the agent at `<folder>/<name>.agent`. It never looks at
    /// the agent that the user may have for other things.
    pub fn open(folder: &Path, name: &str) -> Result<Self, String> {
        Ok(Self {
            key: read_public(&folder.join(name).with_extension("pub"))?,
            socket: folder.join(name).with_extension("agent"),
        })
    }

    fn ask(&self, bytes: &[u8]) -> std::io::Result<Vec<u8>> {
        const SIGN: u8 = 13;
        const NO_FLAGS: [u8; 4] = [0; 4];
        let key = ssh::blob(&self.key[..]);
        let request = [&[SIGN], &ssh::all(&[&key, bytes])[..], &NO_FLAGS].concat();
        let mut agent = UnixStream::connect(&self.socket)?;
        agent.write_all(&ssh::all(&[&request]))?;
        let mut length = [0; 4];
        agent.read_exact(&mut length)?;
        // A signature is much shorter. This only keeps the memory safe.
        let length = u32::from_be_bytes(length).min(1024);
        let mut answer = vec![0; length as usize];
        agent.read_exact(&mut answer)?;
        Ok(answer)
    }
}

impl Signs for Agent {
    fn id(&self) -> Id {
        self.key
    }

    /// OpenSSH's agent takes at most about 256 KB.
    fn sign_bytes(&self, bytes: &[u8]) -> Result<Sig, String> {
        let failed = |why: &str| format!("{}: {why}", self.socket.display());
        let answer = self.ask(bytes).map_err(|e| match e.kind() {
            std::io::ErrorKind::UnexpectedEof => failed("no answer. Perhaps somebody said no"),
            _ => failed(&format!("no answer from the agent: {e}")),
        })?;
        const SIGNED: u8 = 14;
        let signature = answer.last_chunk::<64>().map(|last| Sig::new(*last));
        let signature = signature.filter(|_| answer[0] == SIGNED);
        let signature = signature.ok_or_else(|| {
            failed("the agent did not sign. Either it does not have this key, or somebody said no")
        })?;
        ssh::check(&self.key, bytes, &signature).map_err(|e| failed(&e))?;
        Ok(signature)
    }
}

/// A public key as in the files of `ssh-keygen`: `ssh-ed25519 AAAA... comment`.
pub fn public_key(text: &str) -> Result<Id, String> {
    let mut words = text.split_whitespace();
    let kind = words.next();
    let bytes = words.next().and_then(|key| B64.decode(key).ok());
    let bytes = bytes.filter(|_| kind == Some("ssh-ed25519"));
    let key = bytes.as_ref().and_then(|bytes| bytes.last_chunk::<32>());
    let key = key.filter(|key| Some(ssh::blob(&key[..])) == bytes);
    // Some keys fit any signature.
    let strong = |key: &&[u8; 32]| VerifyingKey::from_bytes(key).is_ok_and(|key| !key.is_weak());
    // The text may be a secret key, so it is not repeated here.
    key.filter(strong).map(|key| Id::new(*key)).ok_or(
        "this is not a public Ed25519 key. One looks like: ssh-ed25519 AAAA... comment".into(),
    )
}

pub fn public_text(key: &Id, comment: &str) -> String {
    let key = B64.encode(ssh::blob(&key[..]));
    format!("ssh-ed25519 {key} {comment}\n")
}

pub fn read_public(file: &Path) -> Result<Id, String> {
    let text = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    public_key(&text).map_err(|e| format!("{}: {e}", file.display()))
}
