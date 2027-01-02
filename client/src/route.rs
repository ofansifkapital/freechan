//! The links inside a board. They name a thread or post by its ID, never by the address of
//! a box, so that they survive a move to other boxes.

use crate::{Id, List};
use freechan_common::v2::{valid_tag, PostRef};
use std::fmt::{self, Display, Write};

#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    /// The pages count from 1.
    List { list: List, page: usize },
    /// What a member wrote: the threads they started, or their replies.
    Member {
        member: Id,
        replies: bool,
        page: usize,
    },
    /// The form for a new thread.
    New,
    /// `post` is the start of a post's ID, long enough that nobody can make another post
    /// with the same one.
    Thread { thread: Id, post: Option<[u8; 8]> },
}

impl Route {
    pub const FRONT: Self = Self::List {
        list: List::Front,
        page: 1,
    };

    /// Another page of the same list.
    pub fn at_page(&self, number: usize) -> Self {
        let mut route = self.clone();
        if let Self::List { page, .. } | Self::Member { page, .. } = &mut route {
            *page = number;
        }
        route
    }

    pub fn to_post(post: &PostRef) -> Self {
        Self::Thread {
            thread: post.thread_id,
            post: Some(post.post_id[..8].try_into().expect("an ID is longer")),
        }
    }

    pub fn parse(link: &str) -> Option<Self> {
        let path = link.trim_start_matches('#').trim_matches('/');
        let parts: Vec<_> = path.split('/').collect();
        let (parts, page) = match &parts[..] {
            [rest @ .., "page", page] => (rest, page.parse().ok().filter(|p| *p > 0)?),
            all => (all, 1),
        };
        let list = |list| Some(Self::List { list, page });
        match parts {
            [] | [""] => list(List::Front),
            ["t", tag] if valid_tag(tag) => list(List::Tag(tag.to_string())),
            ["u", member, rest @ ..] if matches!(rest, [] | ["replies"]) => Some(Self::Member {
                member: Id::new(from_hex(member)?),
                replies: !rest.is_empty(),
                page,
            }),
            _ if page > 1 => None,
            ["new"] => Some(Self::New),
            ["p", thread] => Some(Self::Thread {
                thread: Id::new(from_hex(&thread[..])?),
                post: None,
            }),
            ["p", thread, post] => Some(Self::Thread {
                thread: Id::new(from_hex(&thread[..])?),
                post: Some(from_hex(post)?),
            }),
            _ => None,
        }
    }
}

impl Display for Route {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::List { list, page } => {
                match list {
                    List::Front => f.write_str("#/")?,
                    List::Tag(tag) => write!(f, "#/t/{tag}/")?,
                }
                if *page > 1 {
                    write!(f, "page/{page}")?;
                }
                Ok(())
            }
            Self::Member {
                member,
                replies,
                page,
            } => {
                write!(f, "#/u/{}", hex(&member[..]))?;
                if *replies {
                    f.write_str("/replies")?;
                }
                if *page > 1 {
                    write!(f, "/page/{page}")?;
                }
                Ok(())
            }
            Self::New => f.write_str("#/new"),
            Self::Thread { thread, post: None } => write!(f, "#/p/{}", hex(&thread[..])),
            Self::Thread {
                thread,
                post: Some(post),
            } => write!(f, "#/p/{}/{}", hex(&thread[..]), hex(post)),
        }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    let mut text = String::new();
    for byte in bytes {
        write!(text, "{byte:02x}").expect("writing to memory cannot fail");
    }
    text
}

/// Whether an ID starts with these characters, as `hex` writes them.
pub fn starts_with(id: &Id, start: &str) -> bool {
    let digits = id.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    let mut digits = digits.map(|digit| char::from_digit(digit.into(), 16));
    start.chars().all(|c| digits.next() == Some(Some(c)))
}

/// How a page shows an ID.
pub fn short(id: &Id) -> String {
    hex(&id[..4])
}

/// How a link and a reply write an ID. With only what `short` gives, someone could make another post
/// that starts the same.
pub fn long(id: &Id) -> String {
    hex(&id[..8])
}

pub fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != 2 * N || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok();
    let bytes: Option<Vec<u8>> = (0..N).map(byte).collect();
    bytes?.try_into().ok()
}
