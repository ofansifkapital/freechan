//! What the page of a thread shows.

use crate::{front::shown_title, read_text, Id, TextLine};
use freechan_common::v2::{MediaCommitments, PostRef, PostV2, QuoteAttestation};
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
    pub author: [u8; 32],
    pub posted: i64,
    pub body: Body,
    /// The posts that quote this one, the oldest first.
    pub quoted_by: Vec<PostRef>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Shown {
        text: Vec<TextLine>,
        image: Option<MediaCommitments>,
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
        let hidden = thread.tombstones.contains_key(id);
        for quoted in post.body.post_refs.iter().filter(|_| !hidden) {
            let quoting = (post.body.timestamp, at(*id));
            quoted_by.entry(quoted.post_id).or_default().push(quoting);
        }
    }
    // For its own posts, the thread knows better than a record that anyone can sign.
    let elsewhere = |q: &&QuoteAttestation| q.source_thread_id != thread_id;
    for quote in thread.quotes.values().filter(elsewhere) {
        let source = PostRef {
            post_id: quote.source_post_id,
            thread_id: quote.source_thread_id,
        };
        let quoting = (quote.timestamp, source);
        quoted_by
            .entry(quote.target_post_id)
            .or_default()
            .push(quoting);
    }

    let mut show = |(id, post): (Id, &PostV2)| {
        let mut quoted_by = quoted_by.remove(&id).unwrap_or_default();
        quoted_by.sort();
        quoted_by.dedup();
        let body = match thread.tombstones.get(&id) {
            Some(record) => Body::Hidden(record.reason.clone()),
            None => {
                let known = [&post.body.post_refs[..], &here].concat();
                Body::Shown {
                    text: read_text(&post.body.content, &known),
                    image: post.body.media,
                }
            }
        };
        Post {
            at: at(id),
            author: post.body.author,
            posted: post.body.timestamp,
            body,
            quoted_by: quoted_by.into_iter().map(|(_, source)| source).collect(),
        }
    };
    let hidden = thread.tombstones.contains_key(&thread_id);
    Some(ThreadPage {
        title: (!hidden).then(|| shown_title(first.body.title.as_deref())),
        tags: if hidden {
            vec![]
        } else {
            first.body.tags.clone()
        },
        closed: thread.closed.is_some(),
        posts: posts.into_iter().map(&mut show).collect(),
    })
}
