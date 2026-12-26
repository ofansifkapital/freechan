//! A post, and its note: the signed post without its text.

use crate::{Issuer, SkeletonKeyCredential};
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
/// How much of the text a note holds, in bytes.
const MAX_START: usize = 200;

pub const POST_DOMAIN: &[u8] = b"freechan:post:v4:";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PostRef {
    pub post_id: [u8; 32],
    pub thread_id: [u8; 32],
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaCommitments {
    /// Address of the image.
    pub media_key: [u8; 32],
    /// Hash of the image itself. Clients check it before showing the image.
    pub image_hash: [u8; 32],
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SigningBodyV2 {
    /// The thread that a reply belongs to, so that nobody can copy it into another. The first
    /// post has none, because its own ID becomes the ID of the thread.
    pub thread_id: Option<[u8; 32]>,
    pub author: [u8; 32],
    pub timestamp: i64,
    pub content: String,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub media: Option<MediaCommitments>,
    pub post_refs: Vec<PostRef>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// The part of a post that its author signs. Everything but the text is in it, so it can prove
/// without the text who wrote the post, when, in which thread, and which posts it quotes.
pub struct Head {
    pub thread_id: Option<[u8; 32]>,
    pub author: [u8; 32],
    pub timestamp: i64,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub media: Option<MediaCommitments>,
    pub post_refs: Vec<PostRef>,
    /// The start of the text.
    pub start: String,
    /// Hash of the whole text.
    pub text_hash: [u8; 32],
}

impl Head {
    /// Exactly these bytes are signed and hashed. Changing them breaks every existing post.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = POST_DOMAIN.to_vec();
        b.push(self.thread_id.is_some() as u8);
        b.extend_from_slice(self.thread_id.as_ref().map_or(&[], |id| &id[..]));
        b.extend_from_slice(&self.author);
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        b.push(self.title.is_some() as u8);
        push_text(&mut b, self.title.as_deref().unwrap_or_default());
        b.push(self.tags.len() as u8);
        for tag in &self.tags {
            push_text(&mut b, tag);
        }
        b.push(self.media.is_some() as u8);
        if let Some(m) = self.media {
            b.extend_from_slice(&m.media_key);
            b.extend_from_slice(&m.image_hash);
        }
        b.push(self.post_refs.len() as u8);
        for r in &self.post_refs {
            b.extend_from_slice(&r.post_id);
            b.extend_from_slice(&r.thread_id);
        }
        push_text(&mut b, &self.start);
        b.extend_from_slice(&self.text_hash);
        b
    }

    fn check(&self) -> Result<(), String> {
        let first = self.thread_id.is_none();
        if self.title.is_some() != first || self.tags.is_empty() == first {
            return Err("only the first post has a title and tags, and it needs both".into());
        }
        if let Some(title) = &self.title {
            if title.trim().is_empty() || title.len() > MAX_TITLE_V2 {
                return Err(format!("a title needs 1 to {MAX_TITLE_V2} bytes"));
            }
        }
        if self.tags.len() > MAX_TAGS_V2 {
            return Err(format!("more than {MAX_TAGS_V2} tags"));
        }
        if !self.tags.iter().all(|t| valid_tag(t)) {
            return Err("a tag is not allowed".into());
        }
        if self.post_refs.len() > MAX_POST_REFS {
            return Err(format!("quotes more than {MAX_POST_REFS} posts"));
        }
        if self.start.len() > MAX_START + MORE.len() {
            return Err("the start of the text is too long".into());
        }
        Ok(())
    }
}

/// Small letters without accents, digits, and hyphens.
pub fn valid_tag(tag: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    (1..=MAX_TAG_LEN).contains(&tag.len()) && tag.bytes().all(allowed)
}

/// At the end of a start that is not the whole text.
const MORE: &str = " ...";

impl SigningBodyV2 {
    pub fn head(&self) -> Head {
        let start = &self.content[..self.content.floor_char_boundary(MAX_START)];
        let more = if start == self.content { "" } else { MORE };
        Head {
            thread_id: self.thread_id,
            author: self.author,
            timestamp: self.timestamp,
            title: self.title.clone(),
            tags: self.tags.clone(),
            media: self.media,
            post_refs: self.post_refs.clone(),
            start: format!("{start}{more}"),
            text_hash: *blake3::hash(self.content.as_bytes()).as_bytes(),
        }
    }

    pub fn signing_bytes(&self) -> Vec<u8> {
        self.head().signing_bytes()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PostV2 {
    pub body: SigningBodyV2,
    pub signature: Signature,
    pub credential: SkeletonKeyCredential,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// A post without its text, for the front page, tag pages, profiles, and the threads that it
/// quotes.
pub struct Note {
    pub head: Head,
    pub signature: Signature,
    pub credential: SkeletonKeyCredential,
}

impl PostV2 {
    pub fn note(&self) -> Note {
        Note {
            head: self.body.head(),
            signature: self.signature,
            credential: self.credential.clone(),
        }
    }

    pub fn post_id(&self) -> [u8; 32] {
        post_id(&self.body.head())
    }

    /// Checks everything but the place of the post.
    pub fn verify(&self, issuer: &Issuer) -> Result<(), String> {
        if self.body.content.is_empty() || self.body.content.len() > MAX_POST_TEXT {
            return Err(format!("a post needs 1 to {MAX_POST_TEXT} bytes of text"));
        }
        self.note().verify(issuer)
    }

    pub fn is_op(&self) -> bool {
        self.body.thread_id.is_none()
    }
}

impl Note {
    pub fn post_id(&self) -> [u8; 32] {
        post_id(&self.head)
    }

    /// A thread has the ID of its first post.
    pub fn thread_id(&self) -> [u8; 32] {
        self.head.thread_id.unwrap_or_else(|| self.post_id())
    }

    pub fn is_op(&self) -> bool {
        self.head.thread_id.is_none()
    }

    /// Checks that a member wrote this post, and that it keeps to the limits.
    pub fn verify(&self, issuer: &Issuer) -> Result<(), String> {
        self.head.check()?;
        let author = VerifyingKey::from_bytes(&self.head.author)
            .map_err(|e| format!("bad author key: {e}"))?;
        author
            .verify_strict(&self.head.signing_bytes(), &self.signature)
            .map_err(|e| format!("invalid signature: {e}"))?;
        issuer.check(&self.credential, &self.head.author)
    }
}

fn post_id(head: &Head) -> [u8; 32] {
    *blake3::hash(&head.signing_bytes()).as_bytes()
}

/// With its length, so that text cannot move from one field to the next.
fn push_text(b: &mut Vec<u8>, text: &str) {
    b.extend_from_slice(&(text.len() as u32).to_le_bytes());
    b.extend_from_slice(text.as_bytes());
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
        let head = |title, tags, tag_len, refs| {
            SigningBodyV2 {
                thread_id: None,
                author: [0; 32],
                timestamp: 0,
                content: "x".repeat(MAX_POST_TEXT),
                title: Some("x".repeat(title)),
                tags: vec!["x".repeat(tag_len); tags],
                media: None,
                post_refs: vec![reference; refs],
            }
            .head()
        };
        let valid = |head: Head| head.check().is_ok();
        assert!(valid(head(1, 1, 1, 0)));
        assert!(valid(head(256, 8, 32, 10)));
        for (title, tags, tag_len, refs) in [
            (0, 1, 1, 0),
            (257, 1, 1, 0),
            (1, 0, 1, 0),
            (1, 9, 1, 0),
            (1, 1, 0, 0),
            (1, 1, 33, 0),
            (1, 1, 1, 11),
        ] {
            assert!(!valid(head(title, tags, tag_len, refs)));
        }
        for tag in ["Big", "two words", "\u{e7}ay", "a/b"] {
            let mut bad = head(1, 1, 1, 0);
            bad.tags = vec![tag.into()];
            assert!(!valid(bad), "{tag}");
        }
        let mut long = head(1, 1, 1, 0);
        long.start.push('x');
        assert!(!valid(long));

        let mut reply = head(1, 1, 1, 0);
        reply.thread_id = Some([1; 32]);
        assert!(!valid(reply.clone()));
        reply.title = None;
        assert!(!valid(reply.clone()));
        reply.tags.clear();
        assert!(valid(reply.clone()));
        reply.thread_id = None;
        assert!(!valid(reply));
    }

    #[test]
    fn a_note_holds_the_start_of_the_text() {
        let mut body = SigningBodyV2 {
            thread_id: Some([1; 32]),
            author: [0; 32],
            timestamp: 0,
            content: "\u{e7}".repeat(100),
            title: None,
            tags: vec![],
            media: None,
            post_refs: vec![],
        };
        assert_eq!(body.head().start, body.content);
        body.content.insert(0, 'x');
        let start = "x".to_string() + &"\u{e7}".repeat(99) + " ...";
        assert_eq!(body.head().start, start);
        assert!(body.head().check().is_ok());
    }
}
