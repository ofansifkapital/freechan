//! A post, and its note: the signed post without its text.

use crate::{Admin, Credential, Id, Sig};
use serde::{Deserialize, Serialize};

/// In bytes.
pub const MAX_POST_TEXT: usize = 16 * 1024;
/// In bytes.
pub const MAX_TITLE_V2: usize = 256;
pub const MAX_TAGS_V2: usize = 8;
/// In bytes.
pub const MAX_TAG_LEN: usize = 32;
pub const MAX_POST_REFS: usize = 10;
pub const MAX_NICKNAME: usize = 24;
/// In bytes.
pub const MAX_FILE_NAME: usize = 64;
/// How much of the text a note holds, in bytes.
const MAX_START: usize = 200;

pub const POST_NAMESPACE: &str = "freechan-post";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PostRef {
    pub post_id: Id,
    pub thread_id: Id,
}

/// A file in a box of its own.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct File {
    pub address: Id,
    /// Its name in the box, which is the end of the link to it.
    pub name: String,
    /// Hash of the file itself. Clients check it before showing the file.
    pub hash: Id,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Attachment {
    pub file: File,
    /// A small picture of it. Without one, clients show only the link.
    pub preview: Option<File>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SigningBodyV2 {
    /// The thread that a reply belongs to, so that nobody can copy it into another. The first
    /// post has none, because its own ID becomes the ID of the thread.
    pub thread_id: Option<Id>,
    /// Who admitted the author.
    pub issuer: Id,
    pub author: Id,
    /// Chosen by the author, and not unique.
    pub nickname: Option<String>,
    pub timestamp: i64,
    pub content: String,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub attachment: Option<Attachment>,
    pub post_refs: Vec<PostRef>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// The part of a post that its author signs. Everything but the text is in it, so it can prove
/// without the text who wrote the post, when, in which thread, and which posts it quotes.
pub struct Head {
    pub thread_id: Option<Id>,
    /// Who admitted the author.
    pub issuer: Id,
    pub author: Id,
    /// Chosen by the author, and not unique.
    pub nickname: Option<String>,
    pub timestamp: i64,
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub attachment: Option<Attachment>,
    pub post_refs: Vec<PostRef>,
    /// The start of the text.
    pub start: String,
    /// Hash of the whole text.
    pub text_hash: Id,
}

impl Head {
    /// The author signs exactly these bytes, after the board, and their hash is the ID of the post.
    /// Changing them breaks every existing post.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut b = [&self.issuer[..], &self.author[..]].concat();
        b.push(self.thread_id.is_some() as u8);
        b.extend_from_slice(self.thread_id.as_ref().map_or(&[], |id| &id[..]));
        b.push(self.nickname.is_some() as u8);
        push_text(&mut b, self.nickname.as_deref().unwrap_or_default());
        b.extend_from_slice(&self.timestamp.to_le_bytes());
        b.push(self.title.is_some() as u8);
        push_text(&mut b, self.title.as_deref().unwrap_or_default());
        b.push(self.tags.len() as u8);
        for tag in &self.tags {
            push_text(&mut b, tag);
        }
        let files = self.files();
        b.push(files.len() as u8);
        for file in files {
            b.extend_from_slice(&file.address[..]);
            push_text(&mut b, &file.name);
            b.extend_from_slice(&file.hash[..]);
        }
        b.push(self.post_refs.len() as u8);
        for r in &self.post_refs {
            b.extend_from_slice(&r.post_id[..]);
            b.extend_from_slice(&r.thread_id[..]);
        }
        push_text(&mut b, &self.start);
        b.extend_from_slice(&self.text_hash[..]);
        b
    }

    /// The attachment, then its preview.
    fn files(&self) -> Vec<&File> {
        let attachment = self.attachment.as_ref();
        let files = attachment.map(|a| [Some(&a.file), a.preview.as_ref()]);
        files.into_iter().flatten().flatten().collect()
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
        if !self.nickname.as_ref().is_none_or(|n| valid_nickname(n)) {
            return Err("the nickname is not allowed".into());
        }
        if !self.files().iter().all(|file| valid_file_name(&file.name)) {
            return Err("the name of a file is not allowed".into());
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

/// Small letters without accents, and `_`. So it can never look like a name that is worked out
/// from a key, which has a dot and digits.
pub fn valid_nickname(name: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_lowercase() || b == b'_';
    (1..=MAX_NICKNAME).contains(&name.len()) && name.bytes().all(allowed)
}

/// Safe at the end of a link: it cannot lead out of the box of the file.
pub fn valid_file_name(name: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
    (1..=MAX_FILE_NAME).contains(&name.len()) && name.bytes().all(allowed) && !name.starts_with('.')
}

/// At the end of a start that is not the whole text.
const MORE: &str = " ...";

impl SigningBodyV2 {
    pub fn head(&self) -> Head {
        let start = &self.content[..self.content.floor_char_boundary(MAX_START)];
        let more = if start == self.content { "" } else { MORE };
        Head {
            thread_id: self.thread_id,
            issuer: self.issuer,
            author: self.author,
            nickname: self.nickname.clone(),
            timestamp: self.timestamp,
            title: self.title.clone(),
            tags: self.tags.clone(),
            attachment: self.attachment.clone(),
            post_refs: self.post_refs.clone(),
            start: format!("{start}{more}"),
            text_hash: hash(self.content.as_bytes()),
        }
    }

    pub fn signing_bytes(&self) -> Vec<u8> {
        self.head().signing_bytes()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct PostV2 {
    pub body: SigningBodyV2,
    pub signature: Sig,
    pub credential: Credential,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
/// A post without its text, for the front page, tag pages, profiles, and the threads that it
/// quotes.
pub struct Note {
    pub head: Head,
    pub signature: Sig,
    pub credential: Credential,
}

impl PostV2 {
    pub fn note(&self) -> Note {
        Note {
            head: self.body.head(),
            signature: self.signature,
            credential: self.credential.clone(),
        }
    }

    pub fn post_id(&self) -> Id {
        post_id(&self.body.head())
    }

    /// Checks everything but the place of the post.
    pub fn verify(&self, admin: &Admin) -> Result<(), String> {
        if self.body.content.is_empty() || self.body.content.len() > MAX_POST_TEXT {
            return Err(format!("a post needs 1 to {MAX_POST_TEXT} bytes of text"));
        }
        self.note().verify(admin)
    }

    pub fn is_op(&self) -> bool {
        self.body.thread_id.is_none()
    }
}

impl Note {
    pub fn post_id(&self) -> Id {
        post_id(&self.head)
    }

    /// A thread has the ID of its first post.
    pub fn thread_id(&self) -> Id {
        self.head.thread_id.unwrap_or_else(|| self.post_id())
    }

    pub fn is_op(&self) -> bool {
        self.head.thread_id.is_none()
    }

    /// Checks that a member wrote this post, and that it keeps to the limits.
    pub fn verify(&self, admin: &Admin) -> Result<(), String> {
        self.head.check()?;
        let by = (&self.head.issuer, &self.head.author);
        let (body, signature) = (self.head.signing_bytes(), &self.signature);
        admin.check_member(POST_NAMESPACE, by, &body, signature, &self.credential)
    }
}

fn post_id(head: &Head) -> Id {
    hash(&head.signing_bytes())
}

fn hash(bytes: &[u8]) -> Id {
    Id::new(blake3::hash(bytes).into())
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
            post_id: Id::default(),
            thread_id: Id::default(),
        };
        let head = |title, tags, tag_len, refs| {
            SigningBodyV2 {
                thread_id: None,
                issuer: Id::default(),
                author: Id::default(),
                nickname: None,
                timestamp: 0,
                content: "x".repeat(MAX_POST_TEXT),
                title: Some("x".repeat(title)),
                tags: vec!["x".repeat(tag_len); tags],
                attachment: None,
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
        for (nickname, allowed) in [
            ("a", true),
            ("______", true),
            (&"z".repeat(24), true),
            (&"z".repeat(25), false),
            ("", false),
            ("Big", false),
            ("area51", false),
            ("two words", false),
            ("cthuulkhan.c1597a", false),
            ("o\u{11f}uz", false),
        ] {
            let mut named = head(1, 1, 1, 0);
            named.nickname = Some(nickname.into());
            assert_eq!(valid(named), allowed, "{nickname}");
        }
        for (name, allowed) in [
            ("image.avif", true),
            ("My_file-2.webm", true),
            (&"x".repeat(64), true),
            (&"x".repeat(65), false),
            ("", false),
            ("..", false),
            (".hidden", false),
            ("a/b", false),
            ("a?b", false),
            ("a%2fb", false),
        ] {
            let file = |name: &str| File {
                address: Id::new([1; 32]),
                name: name.into(),
                hash: Id::new([2; 32]),
            };
            let mut with = head(1, 1, 1, 0);
            with.attachment = Some(Attachment {
                file: file(name),
                preview: None,
            });
            assert_eq!(valid(with.clone()), allowed, "{name}");
            with.attachment = Some(Attachment {
                file: file("a"),
                preview: Some(file(name)),
            });
            assert_eq!(valid(with), allowed, "preview {name}");
        }
        let mut long = head(1, 1, 1, 0);
        long.start.push('x');
        assert!(!valid(long));

        let mut reply = head(1, 1, 1, 0);
        reply.thread_id = Some(Id::new([1; 32]));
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
            thread_id: Some(Id::new([1; 32])),
            issuer: Id::default(),
            author: Id::default(),
            nickname: None,
            timestamp: 0,
            content: "\u{e7}".repeat(100),
            title: None,
            tags: vec![],
            attachment: None,
            post_refs: vec![],
        };
        assert_eq!(body.head().start, body.content);
        body.content.insert(0, 'x');
        let start = "x".to_string() + &"\u{e7}".repeat(99) + " ...";
        assert_eq!(body.head().start, start);
        assert!(body.head().check().is_ok());
    }
}
