//! The lists of threads: the front page, the page of a tag, and a month of the archive.

use crate::{Board, Id, ThreadPage};
use freechan_common::v2::{Attachment, Note};
use freechan_index::{IndexState, Page};
use std::{cmp::Reverse, collections::BTreeMap, fmt};
use time::{Date, OffsetDateTime};

/// Replies shown under each thread.
const NEWEST: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum List {
    Front,
    Tag(String),
    /// The threads started in this month.
    Archive(Month),
}

impl List {
    /// What the settings of its box say.
    pub fn page(&self) -> Page {
        match self {
            Self::Front => Page::Front,
            Self::Tag(tag) => Page::Tag(tag.clone()),
            Self::Archive(month) => Page::Archive(month.start(), month.next().start()),
        }
    }
}

/// A month in UTC, shown as `2026-12`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month {
    year: i32,
    month: u8,
}

impl Month {
    /// The month of a time in seconds. `None` far outside of our age.
    pub fn of(time: i64) -> Option<Self> {
        let date = OffsetDateTime::from_unix_timestamp(time).ok()?;
        Self::new(date.year(), date.month().into())
    }

    fn new(year: i32, month: u8) -> Option<Self> {
        let allowed = (1970..=9998).contains(&year) && (1..=12).contains(&month);
        allowed.then_some(Self { year, month })
    }

    pub fn read(text: &str) -> Option<Self> {
        let (year, month) = text.split_once('-')?;
        let read = Self::new(year.parse().ok()?, month.parse().ok()?)?;
        (read.to_string() == text).then_some(read)
    }

    /// When it starts, in seconds.
    fn start(self) -> i64 {
        let month = self.month.try_into().expect("1 to 12");
        let date = Date::from_calendar_date(self.year, month, 1).expect("a year of four digits");
        date.midnight().assume_utc().unix_timestamp()
    }

    fn next(self) -> Self {
        match self.month {
            12 => Self {
                year: self.year + 1,
                month: 1,
            },
            month => Self {
                month: month + 1,
                ..self
            },
        }
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}-{:02}", self.year, self.month)
    }
}

impl Board {
    /// Every month since the board began, the newest first.
    pub fn months(&self, now: i64) -> Vec<Month> {
        let (first, last) = (Month::of(self.began), Month::of(now));
        let mut months: Vec<Month> = std::iter::successors(first, |month| Some(month.next()))
            .take_while(|month| last.is_some_and(|last| *month <= last))
            .collect();
        months.reverse();
        months
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Listing {
    /// The thread with the newest post comes first, and in the archive the newest thread.
    pub threads: Vec<Row>,
    /// Only on the front page: every tag, with its number of threads, the largest first.
    pub tags: Vec<(String, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub thread: Id,
    pub title: String,
    pub excerpt: String,
    pub author: Author,
    /// Anyone can write any tag in a post, but only the admin's tags count. See `known`.
    pub tags: Vec<String>,
    pub attachment: Option<Attachment>,
    pub posted: i64,
    /// The first post counts too. Not in the archive, which has only a few replies.
    pub posts: usize,
    /// The newest replies, the oldest of them first.
    pub newest: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Author {
    pub id: Id,
    /// The name that they chose, for this post.
    pub nickname: Option<String>,
    /// Since when they have their key.
    pub since: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub post: Id,
    pub text: String,
    pub posted: i64,
}

/// `now` is in seconds.
pub fn listing(list: &List, index: &IndexState, now: i64) -> Listing {
    // Dates come from the authors. One in the future must not hold a thread at the top.
    let date = |n: &Note| match n.head.timestamp {
        future if future > now + 3600 => 0,
        date => date.min(now),
    };
    let shown = |n: &Note| n.head.timestamp.min(now);
    let mut replies: BTreeMap<Id, Vec<(Id, &Note)>> = BTreeMap::new();
    let whole = !matches!(list, List::Archive(_));
    for (id, note) in index.notes.iter().filter(|_| whole) {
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
            author: Author {
                id: first.head.author,
                nickname: first.head.nickname.clone(),
                since: first.credential.since(),
            },
            tags: first.head.tags.clone(),
            attachment: first.head.attachment.clone(),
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
    let threads: Vec<Row> = threads.into_iter().map(|(_, row)| row).collect();

    let count = |tag: &String| threads.iter().filter(|t| t.tags.contains(tag)).count();
    let tags = index.tags.iter().flat_map(|list| &list.tags);
    let mut tags: Vec<_> = tags.map(|t| (t.clone(), count(t))).collect();
    tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    Listing { threads, tags }
}

/// The replies to show under a thread: the best and the newest. The two newest until the thread
/// was read, and if none is good or the best is the newest.
pub fn best_and_newest(row: &Row, thread: Option<&ThreadPage>) -> Vec<Line> {
    let best = thread.and_then(ThreadPage::best);
    match (best, row.newest.last()) {
        (Some(best), Some(newest)) if best.at.post_id != newest.post => {
            let best = Line {
                post: best.at.post_id,
                text: best.start.clone(),
                posted: best.posted,
            };
            vec![best, newest.clone()]
        }
        _ => row.newest.clone(),
    }
}

/// Those of the tags of a post that the admin made. `all` comes from the front page.
pub fn known(tags: &[String], all: &[(String, usize)]) -> Vec<String> {
    let made = |tag: &&String| all.iter().any(|(known, _)| known == *tag);
    tags.iter().filter(made).cloned().collect()
}

/// "1 post", or "12 posts".
pub fn posts(count: usize) -> String {
    format!("{count} {}", if count == 1 { "post" } else { "posts" })
}

/// The day of a time in seconds, in UTC, as `2026-12-26`.
pub fn day(time: i64) -> Option<String> {
    let date = OffsetDateTime::from_unix_timestamp(time).ok()?.date();
    let month: u8 = date.month().into();
    Some(format!("{}-{month:02}-{:02}", date.year(), date.day()))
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
