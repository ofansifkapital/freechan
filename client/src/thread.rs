//! What the page of a thread shows.

use crate::{read_text, scores, text::start, Author, Id, Piece, Score, TextLine, Weights};
use freechan_common::v2::{Attachment, PostRef, PostV2};
use freechan_thread_shard::{ThreadShardState, MAX_POSTS};
use std::{collections::BTreeMap, rc::Rc};

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadPage {
    /// `None` if the first post is hidden.
    pub title: Option<String>,
    pub tags: Vec<String>,
    /// Why nobody can reply any more.
    pub over: Option<String>,
    /// The first post, then the replies by date.
    pub posts: Vec<Post>,
    /// By voter and post.
    pub votes: Rc<BTreeMap<Id, BTreeMap<Id, bool>>>,
}

impl ThreadPage {
    /// What is attached to the posts that are shown.
    pub fn attachments(&self) -> impl Iterator<Item = &Attachment> {
        self.posts.iter().filter_map(|post| match &post.body {
            Body::Shown { attachment, .. } => attachment.as_ref(),
            Body::Hidden(_) => None,
        })
    }

    /// The post with an ID that starts like this.
    pub fn find(&self, id: &[u8]) -> Option<&Post> {
        self.posts.iter().find(|p| p.at.post_id.starts_with(id))
    }

    pub fn vote(&self, voter: &Id, post: &Id) -> Option<bool> {
        self.votes.get(voter)?.get(post).copied()
    }

    /// The reply with the best votes, the older one of two. `None` if no reply has more for it than
    /// against it.
    pub fn best(&self) -> Option<&Post> {
        let replies = self.posts.iter().skip(1).rev();
        let shown = replies.filter(|p| matches!(p.body, Body::Shown { .. }));
        let good = shown.filter(|p| p.score.good > p.score.junk);
        good.max_by_key(|p| p.score.good - p.score.junk)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    pub at: PostRef,
    pub author: Author,
    pub posted: i64,
    /// The start of the text. Empty if the post is hidden.
    pub start: String,
    pub body: Body,
    pub score: Score,
    /// The posts that quote this one, the oldest first.
    pub quoted_by: Vec<PostRef>,
}

impl Post {
    /// The posts that its text names.
    pub fn names(&self) -> Vec<PostRef> {
        let Body::Shown { text, .. } = &self.body else {
            return vec![];
        };
        let pieces = text.iter().flat_map(|line| &line.pieces);
        let named = pieces.filter_map(|piece| match piece {
            Piece::Post(_, post) => Some(*post),
            _ => None,
        });
        named.collect()
    }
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

/// Only a closed thread is safe from replies with false old dates.
fn is_full(thread: &ThreadShardState) -> bool {
    thread.replies.len() >= MAX_POSTS - 1
}

/// Why nobody can reply to a thread any more.
pub(crate) fn over(thread: &ThreadShardState) -> Option<String> {
    if thread.closed.is_some() {
        return Some("This thread is closed.".into());
    }
    is_full(thread).then(|| format!("This thread is full: it has {MAX_POSTS} posts."))
}

/// `None` if the thread has no first post.
pub fn thread_page(
    thread_id: Id,
    thread: &ThreadShardState,
    weights: &Weights,
) -> Option<ThreadPage> {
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

    let scores = scores(thread, weights);
    let mut show = |(id, post): (Id, &PostV2)| {
        let mut quoted_by = quoted_by.remove(&id).unwrap_or_default();
        quoted_by.sort();
        quoted_by.dedup();
        let hidden = thread.moderation.is_hidden(&id);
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
                nickname: post.body.nickname.clone().filter(|_| !hidden),
                since: post.credential.since(),
            },
            posted: post.body.timestamp,
            start: match body {
                Body::Shown { .. } => start(&post.body.head()),
                Body::Hidden(_) => String::new(),
            },
            body,
            score: scores.get(&id).copied().unwrap_or_default(),
            quoted_by: quoted_by.into_iter().map(|(_, source)| source).collect(),
        }
    };
    let hidden = thread.moderation.is_hidden(&thread_id);
    let votes = thread
        .ballots
        .iter()
        .map(|(voter, b)| (*voter, b.lines.clone()));
    Some(ThreadPage {
        title: first.body.title.clone().filter(|_| !hidden),
        tags: if hidden {
            vec![]
        } else {
            first.body.tags.clone()
        },
        over: over(thread),
        posts: posts.into_iter().map(&mut show).collect(),
        votes: Rc::new(votes.collect()),
    })
}
