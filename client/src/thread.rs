//! What the page of a thread shows.

use crate::{read_text, Author, Id, TextLine};
use freechan_common::v2::{Attachment, PostRef, PostV2};
use freechan_thread_shard::ThreadShardState;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadPage {
    /// `None` if the first post is hidden.
    pub title: Option<String>,
    pub tags: Vec<String>,
    pub closed: bool,
    /// The first post, then the replies by date.
    pub posts: Vec<Post>,
}

impl ThreadPage {
    /// The post with an ID that starts like this.
    pub fn find(&self, id: &[u8]) -> Option<&Post> {
        self.posts.iter().find(|p| p.at.post_id.starts_with(id))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    pub at: PostRef,
    pub author: Author,
    pub posted: i64,
    pub body: Body,
    /// The posts that quote this one, the oldest first.
    pub quoted_by: Vec<PostRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Shown {
        text: Vec<TextLine>,
        attachment: Option<Attachment>,
    },
    /// With the reason that the admin gave.
    Hidden(String),
}

/// `None` if the thread has no first post.
pub fn thread_page(thread_id: Id, thread: &ThreadShardState) -> Option<ThreadPage> {
    let first = thread.op.as_ref()?;
    let mut replies: Vec<(Id, &PostV2)> = thread.replies.iter().map(|(id, p)| (*id, p)).collect();
    replies.sort_by_key(|(id, p)| (p.body.timestamp, *id));
    let posts: Vec<_> = [(thread_id, first)].into_iter().chain(replies).collect();
    let at = |post_id| PostRef { post_id, thread_id };
    let here: Vec<PostRef> = posts.iter().map(|(id, _)| at(*id)).collect();

    let mut quoted_by: BTreeMap<Id, Vec<(i64, PostRef)>> = BTreeMap::new();
    for (id, post) in &posts {
        let hidden = thread.moderation.is_hidden(id);
        for quoted in post.body.post_refs.iter().filter(|_| !hidden) {
            let quoting = (post.body.timestamp, at(*id));
            quoted_by.entry(quoted.post_id).or_default().push(quoting);
        }
    }
    for (id, note) in &thread.quotes {
        let source = PostRef {
            post_id: *id,
            thread_id: note.thread_id(),
        };
        for quoted in &note.head.post_refs {
            let quoting = (note.head.timestamp, source);
            quoted_by.entry(quoted.post_id).or_default().push(quoting);
        }
    }

    let mut show = |(id, post): (Id, &PostV2)| {
        let mut quoted_by = quoted_by.remove(&id).unwrap_or_default();
        quoted_by.sort();
        quoted_by.dedup();
        let body = match thread.moderation.hidden.get(&id) {
            Some(record) => Body::Hidden(record.reason.clone()),
            None => {
                let known = [&post.body.post_refs[..], &here].concat();
                Body::Shown {
                    text: read_text(&post.body.content, &known),
                    attachment: post.body.attachment.clone(),
                }
            }
        };
        Post {
            at: at(id),
            author: Author {
                id: post.body.author,
                nickname: post.body.nickname.clone(),
                since: post.credential.since(),
            },
            posted: post.body.timestamp,
            body,
            quoted_by: quoted_by.into_iter().map(|(_, source)| source).collect(),
        }
    };
    let hidden = thread.moderation.is_hidden(&thread_id);
    Some(ThreadPage {
        title: first.body.title.clone().filter(|_| !hidden),
        tags: if hidden {
            vec![]
        } else {
            first.body.tags.clone()
        },
        closed: thread.closed.is_some(),
        posts: posts.into_iter().map(&mut show).collect(),
    })
}
