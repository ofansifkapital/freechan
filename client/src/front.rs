//! What the front page shows.

use crate::Id;
use freechan_common::v2::{MediaCommitments, Note};
use freechan_index::IndexState;
use std::{cmp::Reverse, collections::BTreeMap};

/// Replies shown under each thread.
const NEWEST: usize = 2;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrontPage {
    /// The thread with the newest post comes first.
    pub threads: Vec<Row>,
    /// Every tag, with its number of threads, the largest first.
    pub tags: Vec<(String, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub thread: Id,
    pub title: String,
    pub excerpt: String,
    pub tags: Vec<String>,
    pub image: Option<MediaCommitments>,
    pub posted: i64,
    /// The first post counts too.
    pub posts: usize,
    /// The newest replies, the oldest of them first.
    pub newest: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub post: Id,
    pub text: String,
    pub posted: i64,
}

/// `now` is in seconds.
pub fn front_page(index: &IndexState, now: i64) -> FrontPage {
    // Dates come from the authors. One in the future must not hold a thread at the top.
    let date = |n: &Note| match n.head.timestamp {
        future if future > now + 3600 => 0,
        date => date.min(now),
    };
    let shown = |n: &Note| n.head.timestamp.min(now);
    let mut replies: BTreeMap<Id, Vec<(Id, &Note)>> = BTreeMap::new();
    for (id, note) in &index.notes {
        if let Some(thread) = note.head.thread_id {
            replies.entry(thread).or_default().push((*id, note));
        }
    }
    let mut threads = Vec::new();
    for (thread, first) in index.notes.iter().filter(|(_, n)| n.is_op()) {
        let mut replies = replies.remove(thread).unwrap_or_default();
        replies.sort_by_key(|(id, n)| (date(n), *id));
        let newest = replies.last().map_or(0, |(_, n)| date(n)).max(date(first));
        let line = |(post, n): &(Id, &Note)| Line {
            post: *post,
            text: n.head.start.clone(),
            posted: shown(n),
        };
        let row = Row {
            thread: *thread,
            title: first.head.title.clone().unwrap_or_default(),
            excerpt: first.head.start.clone(),
            tags: first.head.tags.clone(),
            image: first.head.media,
            posted: shown(first),
            posts: 1 + replies.len(),
            newest: replies[replies.len().saturating_sub(NEWEST)..]
                .iter()
                .map(line)
                .collect(),
        };
        threads.push((Reverse(newest), row));
    }
    threads.sort_by_key(|(newest, row)| (*newest, row.thread));
    let mut threads: Vec<Row> = threads.into_iter().map(|(_, row)| row).collect();

    // Anyone can write any tag in a post, but only the admin's tags count.
    let known = index
        .tags
        .as_ref()
        .map(|t| t.tags.clone())
        .unwrap_or_default();
    for row in &mut threads {
        row.tags.retain(|tag| known.contains(tag));
    }
    let count = |tag: &String| threads.iter().filter(|t| t.tags.contains(tag)).count();
    let mut tags: Vec<_> = known.iter().map(|t| (t.clone(), count(t))).collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    FrontPage { threads, tags }
}

/// "1 post", or "12 posts".
pub fn posts(count: usize) -> String {
    format!("{count} {}", if count == 1 { "post" } else { "posts" })
}

/// How long ago something was, from two times in seconds.
pub fn ago(then: i64, now: i64) -> String {
    let past = now.saturating_sub(then);
    let units = [
        (365 * 86400, "y"),
        (30 * 86400, "mo"),
        (86400, "d"),
        (3600, "h"),
        (60, "m"),
    ];
    match units.iter().find(|(length, _)| past >= *length) {
        Some((length, unit)) => format!("{}{unit} ago", past / length),
        None => "just now".into(),
    }
}
