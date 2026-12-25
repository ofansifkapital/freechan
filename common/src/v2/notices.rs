//! Notes about posts, for the front page, tag pages and profiles.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

pub mod serde_sig {
    use ed25519_dalek::Signature;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(sig: &Signature, ser: S) -> Result<S::Ok, S::Error> {
        sig.to_bytes().serialize(ser)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Signature, D::Error> {
        let v: Vec<u8> = Deserialize::deserialize(de)?;
        let b: [u8; 64] = v
            .try_into()
            .map_err(|_| serde::de::Error::custom("sig must be 64 bytes"))?;
        Signature::from_slice(&b).map_err(|_| serde::de::Error::custom("bad signature"))
    }
}

pub const REGISTER_THREAD_DOMAIN: &[u8] = b"freechan:register-thread:v1:";
pub const POST_NOTICE_DOMAIN: &[u8] = b"freechan:post-notice:v1:";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Announces a new thread.
pub struct RegisterThread {
    pub thread_id: [u8; 32],
    pub title: String,
    pub tags: Vec<String>,
    pub excerpt: String,
    pub thumb: Option<[u8; 32]>,
    /// Hash of the image itself, so that lists can check it without opening the thread.
    pub thumb_hash: Option<[u8; 32]>,
    pub author: [u8; 32],
    pub ts: i64,
    #[serde(with = "serde_sig")]
    pub signature: Signature,
}

impl RegisterThread {
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(REGISTER_THREAD_DOMAIN);
        b.extend_from_slice(&self.thread_id);
        b.extend_from_slice(self.title.as_bytes());
        for t in &self.tags {
            b.extend_from_slice(t.as_bytes());
            b.push(0);
        }
        b.extend_from_slice(self.excerpt.as_bytes());
        match self.thumb {
            Some(_) => b.push(1),
            None => b.push(0),
        }
        if let Some(t) = &self.thumb {
            b.extend_from_slice(t);
            match self.thumb_hash {
                Some(h) => {
                    b.push(1);
                    b.extend_from_slice(&h[..]);
                }
                None => b.push(0),
            }
        }
        b.extend_from_slice(&self.author);
        b.extend_from_slice(&self.ts.to_le_bytes());
        b
    }

    pub fn verify(&self) -> Result<(), String> {
        let vk =
            VerifyingKey::from_bytes(&self.author).map_err(|_| "bad author key".to_string())?;
        vk.verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|_| "registration signature invalid".to_string())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// Announces a post, with the start of its text.
pub struct PostNotice {
    pub thread_id: [u8; 32],
    pub reply_post_id: [u8; 32],
    pub author: [u8; 32],
    pub ts: i64,
    pub action: NoticeAction,
    pub preview: String,
    #[serde(with = "serde_sig")]
    pub signature: Signature,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeAction {
    Op,
    Reply,
}

impl PostNotice {
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend_from_slice(POST_NOTICE_DOMAIN);
        b.extend_from_slice(&self.thread_id);
        b.extend_from_slice(&self.reply_post_id);
        b.extend_from_slice(&self.author);
        b.extend_from_slice(&self.ts.to_le_bytes());
        b.extend_from_slice(match self.action {
            NoticeAction::Op => b"O",
            NoticeAction::Reply => b"R",
        });
        b.extend_from_slice(self.preview.as_bytes());
        b
    }

    pub fn verify(&self) -> Result<(), String> {
        let vk =
            VerifyingKey::from_bytes(&self.author).map_err(|_| "bad author key".to_string())?;
        vk.verify_strict(&self.signing_bytes(), &self.signature)
            .map_err(|_| "notice signature invalid".to_string())
    }
}
