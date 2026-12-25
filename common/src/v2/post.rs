//! A post, and how its ID is worked out.

use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};

/// In bytes.
pub const MAX_POST_TEXT: usize = 16 * 1024;
/// In bytes.
pub const MAX_TITLE_V2: usize = 256;
pub const MAX_TAGS_V2: usize = 8;
/// In bytes.
pub const MAX_TAG_LEN: usize = 32;
pub const MAX_POST_REFS: usize = 10;

pub const POST_DOMAIN: &[u8] = b"freechan:post:v3:";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PostRef {
    pub post_id: [u8; 32],
    pub thread_id: [u8; 32],
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// The part of a post that its author signs.
pub struct SigningBodyV2 {
    #[serde(default)]
    /// The thread that a reply belongs to, so that nobody can copy it into another. The first
    /// post has none, because its own ID becomes the ID of the thread.
    pub thread_id: Option<[u8; 32]>,
    pub author: [u8; 32],
    #[serde(default)]
    pub author_name: Option<String>,
    pub timestamp: i64,
    pub content: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub media: Option<MediaCommitments>,
    #[serde(default)]
    pub post_refs: Vec<PostRef>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaCommitments {
    /// Address of the image.
    pub media_key: [u8; 32],
    /// Hash of the image itself. Clients check it before showing the image.
    pub image_hash: [u8; 32],
}

impl SigningBodyV2 {
    /// Exactly these bytes are signed and hashed. Changing them breaks every existing post.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(256 + self.content.len());
        b.extend_from_slice(POST_DOMAIN);
        b.push(self.thread_id.is_some() as u8);
        b.extend_from_slice(self.thread_id.as_ref().map_or(&[], |id| &id[..]));
        b.extend_from_slice(&self.author);
        push_name_block(&mut b, self.author_name.as_deref());
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        push_len_block(&mut b, self.content.as_bytes());
        push_name_block(&mut b, self.title.as_deref());
        push_tags_block(&mut b, &self.tags);
        match self.media {
            Some(m) => {
                b.push(1);
                b.extend_from_slice(&m.media_key);
                b.extend_from_slice(&m.image_hash);
            }
            None => b.push(0),
        }
        b.push(self.post_refs.len().min(MAX_POST_REFS) as u8);
        for r in self.post_refs.iter().take(MAX_POST_REFS) {
            b.extend_from_slice(&r.post_id);
            b.extend_from_slice(&r.thread_id);
        }
        b
    }

    pub fn validate_structure(&self) -> Result<(), String> {
        if self.content.is_empty() {
            return Err("empty content".into());
        }
        if self.content.len() > MAX_POST_TEXT {
            return Err(format!("content exceeds {MAX_POST_TEXT} bytes"));
        }
        if self.title.is_some() != self.thread_id.is_none() {
            return Err("the first post has a title, and a reply has none".into());
        }
        if let Some(t) = &self.title {
            if t.len() > MAX_TITLE_V2 {
                return Err(format!("title exceeds {MAX_TITLE_V2} bytes"));
            }
        }
        if self.tags.len() > MAX_TAGS_V2 {
            return Err(format!("more than {MAX_TAGS_V2} tags"));
        }
        if self.tags.iter().any(|t| t.len() > MAX_TAG_LEN) {
            return Err(format!("tag exceeds {MAX_TAG_LEN} bytes"));
        }
        if self.post_refs.len() > MAX_POST_REFS {
            return Err(format!("more than {MAX_POST_REFS} post_refs"));
        }
        if let Some(name) = &self.author_name {
            validate_name_chars(name)?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PostV2 {
    pub body: SigningBodyV2,
    pub signature: Signature,
    pub credential: crate::SkeletonKeyCredential,
}

impl PostV2 {
    pub fn post_id(&self) -> [u8; 32] {
        post_id_from_signing_bytes(&self.body)
    }

    pub fn verify_signature(&self) -> Result<(), String> {
        let vk = VerifyingKey::from_bytes(&self.body.author)
            .map_err(|e| format!("bad author key: {e}"))?;
        vk.verify_strict(&self.body.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid signature: {e}"))
    }

    pub fn is_op(&self) -> bool {
        self.body.thread_id.is_none()
    }
}

pub fn post_id_from_signing_bytes(body: &SigningBodyV2) -> [u8; 32] {
    let bytes = body.signing_bytes();
    *blake3::hash(&bytes).as_bytes()
}

/// A thread has the ID of its first post.
pub fn thread_id_from_op(op_body: &SigningBodyV2) -> [u8; 32] {
    post_id_from_signing_bytes(op_body)
}

fn push_len_block(buf: &mut Vec<u8>, bytes: &[u8]) {
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

fn push_name_block(buf: &mut Vec<u8>, name: Option<&str>) {
    match name {
        Some(n) => {
            buf.push(1);
            push_len_block(buf, n.as_bytes());
        }
        None => buf.push(0),
    }
}

fn push_tags_block(buf: &mut Vec<u8>, tags: &[String]) {
    buf.push(tags.len().min(u8::MAX as usize) as u8);
    for t in tags {
        push_len_block(buf, t.as_bytes());
    }
}

fn validate_name_chars(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > crate::MAX_AUTHOR_NAME {
        return Err(format!(
            "name length must be 1..={}",
            crate::MAX_AUTHOR_NAME
        ));
    }
    if !name
        .bytes()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    {
        return Err("name must be lowercase [a-z0-9_]".into());
    }
    if name.starts_with('_') || name.ends_with('_') {
        return Err("name must not start or end with underscore".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_post_may_reach_each_limit_and_not_pass_it() {
        let reference = PostRef {
            post_id: [0; 32],
            thread_id: [0; 32],
        };
        let post = |text, title, tags, tag_len, refs, name| SigningBodyV2 {
            thread_id: None,
            author: [0; 32],
            author_name: Some("x".repeat(name)),
            timestamp: 0,
            content: "x".repeat(text),
            title: Some("x".repeat(title)),
            tags: vec!["x".repeat(tag_len); tags],
            media: None,
            post_refs: vec![reference; refs],
        };
        let valid = |post: SigningBodyV2| post.validate_structure().is_ok();
        assert!(valid(post(1, 0, 0, 0, 0, 1)));
        assert!(valid(post(16384, 256, 8, 32, 10, 24)));
        assert!(!valid(post(0, 256, 8, 32, 10, 24)));
        assert!(!valid(post(16385, 256, 8, 32, 10, 24)));
        assert!(!valid(post(16384, 257, 8, 32, 10, 24)));
        assert!(!valid(post(16384, 256, 9, 32, 10, 24)));
        assert!(!valid(post(16384, 256, 8, 33, 10, 24)));
        assert!(!valid(post(16384, 256, 8, 32, 11, 24)));
        assert!(!valid(post(16384, 256, 8, 32, 10, 25)));
        let mut reply = post(1, 0, 0, 0, 0, 1);
        reply.thread_id = Some([1; 32]);
        assert!(!valid(reply.clone()));
        reply.title = None;
        assert!(valid(reply.clone()));
        reply.thread_id = None;
        assert!(!valid(reply));
    }
}
