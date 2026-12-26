//! The keys of a board, in a folder on a computer that is never online.

use crate::{admit, certify, new_key, public};
use ed25519_dalek::SigningKey;
use freechan_client::{from_hex, hex, name, Id, Member};
use freechan_common::IssuerCert;
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::{fs, os::unix::fs::*, path::Path, path::PathBuf};

/// What everyone may know.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Public {
    pub admin: Id,
    pub issuer: IssuerCert,
    /// Signs the webUI.
    pub page: Id,
}

impl Public {
    pub fn read(file: &Path) -> Result<Self, String> {
        let json = fs::read_to_string(file).map_err(|e| failed(file, e))?;
        serde_json::from_str(&json).map_err(|e| failed(file, e))
    }
}

pub struct Keys {
    pub admin: SigningKey,
    pub issuer: SigningKey,
    pub page: SigningKey,
    pub public: Public,
    folder: PathBuf,
}

fn failed(file: &Path, why: impl std::fmt::Display) -> String {
    format!("{}: {why}", file.display())
}

/// Never replaces a file, also not through a link, and only the owner can read the new one.
pub fn write_new(file: &Path, contents: &[u8]) -> Result<(), String> {
    let mut new = fs::OpenOptions::new();
    let new = new.write(true).create_new(true).mode(0o600).open(file);
    let written = new.and_then(|mut f| f.write_all(contents).and_then(|()| f.sync_all()));
    written.map_err(|e| failed(file, e))
}

fn read_secret(file: &Path) -> Result<SigningKey, String> {
    let about = fs::metadata(file).map_err(|e| failed(file, e))?;
    if about.permissions().mode() & 0o077 != 0 {
        return Err(failed(
            file,
            "other accounts can open this key. Run: chmod 600",
        ));
    }
    let text = fs::read_to_string(file).map_err(|e| failed(file, e))?;
    let secret = from_hex(text.trim()).ok_or_else(|| failed(file, "this is not a key"))?;
    Ok(SigningKey::from_bytes(&secret))
}

impl Keys {
    /// Makes the keys of a new board, in a new folder.
    pub fn make(folder: &Path, now: i64) -> Result<Self, String> {
        let mut new = fs::DirBuilder::new();
        new.mode(0o700)
            .create(folder)
            .map_err(|e| failed(folder, e))?;
        let (admin, issuer, page) = (new_key(), new_key(), new_key());
        for (name, key) in [("admin", &admin), ("issuer", &issuer), ("page", &page)] {
            let text = hex(&key.to_bytes()) + "\n";
            write_new(&folder.join(name).with_extension("key"), text.as_bytes())?;
        }
        let all = Public {
            admin: public(&admin),
            issuer: certify(&admin, &issuer, now),
            page: public(&page),
        };
        let json = serde_json::to_string(&all).map_err(|e| e.to_string())?;
        write_new(&folder.join("public.json"), json.as_bytes())?;
        Self::read(folder)
    }

    pub fn read(folder: &Path) -> Result<Self, String> {
        let key = |name: &str| read_secret(&folder.join(name).with_extension("key"));
        let keys = Self {
            admin: key("admin")?,
            issuer: key("issuer")?,
            page: key("page")?,
            public: Public::read(&folder.join("public.json"))?,
            folder: folder.into(),
        };
        let all = &keys.public;
        let fits = all.admin == public(&keys.admin)
            && all.issuer.issuer_bytes() == Some(public(&keys.issuer))
            && all.page == public(&keys.page);
        fits.then_some(keys)
            .ok_or_else(|| failed(folder, "the keys and public.json do not belong together"))
    }

    /// For the next webUI. Freenet keeps the one with the highest version, so this never goes back,
    /// even when the clock does.
    pub fn next_version(&self, now: i64) -> Result<u32, String> {
        let file = self.folder.join("page.version");
        let last = match fs::read_to_string(&file) {
            Ok(last) => last.trim().parse().map_err(|e| failed(&file, e))?,
            Err(e) if e.kind() == ErrorKind::NotFound => 0i64,
            Err(e) => return Err(failed(&file, e)),
        };
        let next = u32::try_from(now.max(last + 1)).map_err(|_| "the clock is wrong")?;
        fs::write(&file, next.to_string()).map_err(|e| failed(&file, e))?;
        Ok(next)
    }

    /// Makes a SkeletonKey, and writes it to a file with the name of the member.
    pub fn admit(&self, now: i64) -> Result<(PathBuf, Member), String> {
        let key = new_key();
        let credential = admit(&self.issuer, &key, now);
        let member = Member { key, credential };
        let folder = self.folder.join("members");
        let mut new = fs::DirBuilder::new();
        new.recursive(true)
            .mode(0o700)
            .create(&folder)
            .map_err(|e| failed(&folder, e))?;
        let file = folder.join(name(&member.id()) + ".skeletonkey");
        write_new(&file, member.export().as_bytes())?;
        Ok((file, member))
    }
}
