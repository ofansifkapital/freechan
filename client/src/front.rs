//! What the front page shows.

use crate::Id;
use freechan_common::v2::{MediaCommitments, NoticeAction, PostNotice};
use freechan_index::IndexState;

/// Replies shown under each thread.
const NEWEST: usize = 2;
/// Characters shown of a reply. The contract does not limit them.
const PREVIEW: usize = 256;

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

/// `now` is in seconds. A date in the future counts as now.
pub fn front_page(index: &IndexState, now: i64) -> FrontPage {
    let hidden = |post: &Id| index.tombstoned.contains_key(post);
    let mut threads: Vec<(i64, Row)> = index
        .threads
        .values()
        .filter(|t| !hidden(&t.thread_id))
        .map(|t| {
            let notes = index.notices.get(&t.thread_id).map_or(&[][..], |n| n);
            let shown = |n: &&PostNotice| {
                let is_first = n.reply_post_id == t.thread_id;
                !hidden(&n.reply_post_id)
                    && !index.bans.contains(&n.author)
                    && is_first == (n.action == NoticeAction::Op)
            };
            let (first, mut replies): (Vec<&PostNotice>, Vec<&PostNotice>) = notes
                .iter()
                .filter(shown)
                .partition(|n| n.action == NoticeAction::Op);
            replies.sort_by_key(|n| (n.ts, n.reply_post_id));
            let posted = first.first().map_or(t.last_activity, |n| n.ts).min(now);
            let newest = replies.last().map_or(posted, |n| n.ts.min(now).max(posted));
            let row = Row {
                thread: t.thread_id,
                title: shown_title(Some(&t.title)),
                excerpt: t.excerpt.clone(),
                tags: t.tags.clone(),
                image: t
                    .thumb
                    .zip(t.thumb_hash)
                    .map(|(media_key, image_hash)| MediaCommitments {
                        media_key,
                        image_hash,
                    }),
                posted,
                posts: 1 + replies.len(),
                newest: replies[replies.len().saturating_sub(NEWEST)..]
                    .iter()
                    .map(|n| Line {
                        post: n.reply_post_id,
                        text: n.preview.chars().take(PREVIEW).collect(),
                        posted: n.ts.min(now),
                    })
                    .collect(),
            };
            (newest, row)
        })
        .collect();
    threads.sort_by_key(|(newest, row)| (std::cmp::Reverse(*newest), row.thread));

    let count = |tag: &String| {
        let threads = index.registry.iter();
        threads
            .filter(|t| t.tags.contains(tag) && !hidden(&t.thread_id))
            .count()
    };
    let mut tags: Vec<_> = index.tags.iter().map(|t| (t.clone(), count(t))).collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    FrontPage {
        threads: threads.into_iter().map(|(_, row)| row).collect(),
        tags,
    }
}

/// A thread may have no title.
pub(crate) fn shown_title(title: Option<&str>) -> String {
    let title = title.filter(|title| !title.trim().is_empty());
    title.unwrap_or("Untitled thread").into()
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
