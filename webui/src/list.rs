//! The lists of threads: the front page, the page of a tag, and a month of the archive.

use crate::reader::Lookup;
use crate::vote::{Buttons, Fold, Folded, Votes};
use crate::{attachment::Attached, compose::Session, thread::By, Go, Heading, Note, Tags, Time};
use dioxus::prelude::*;
use freechan_client::{
    best_and_newest, hex, posts, Board, Id, Line, List, Listing, Route, Row, Score, ThreadPage,
};
use freechan_common::v2::PostRef;

const THREADS_ON_A_PAGE: usize = 40;

/// The threads on this page of a list.
pub fn on_page(threads: &[Row], page: usize) -> impl Iterator<Item = &Row> {
    let skip = THREADS_ON_A_PAGE.saturating_mul(page - 1);
    threads.iter().skip(skip).take(THREADS_ON_A_PAGE)
}

/// `found` is `None` if the box does not exist: then nobody has put a thread in it.
#[component]
pub fn Threads(board: Board, list: List, found: Option<Listing>, page: usize) -> Element {
    let shown = use_context::<crate::reader::Shown>();
    let session = use_context::<Session>();
    let threads = found.unwrap_or_default().threads;
    let pages = threads.len().div_ceil(THREADS_ON_A_PAGE);
    let here = on_page(&threads, page).cloned();
    let me = session.member.read().as_ref().map(|member| member.id());
    let read = |thread: Id| match shown.threads.read().get(&thread) {
        Some(Lookup::Found(page)) => Some(page.clone()),
        _ => None,
    };
    let all = shown.tags().into_iter().map(|(tag, _)| tag).collect();
    rsx! {
        Title { board: board.name.clone(), list: list.clone() }
        if let List::Archive(_) = list {
            p { class: "meta months",
                "/"
                for month in board.months(crate::now()) {
                    " "
                    Go { to: Route::List { list: List::Archive(month), page: 1 }, "{month}" }
                    " /"
                }
            }
            for row in here {
                Old { key: "{hex(&row.thread[..])}", row }
            }
        } else {
            if me.is_some() {
                p { class: "new", Go { to: Route::New, "+ new thread" } }
            }
            for row in here {
                Entry { key: "{hex(&row.thread[..])}", page: read(row.thread), row, me }
            }
        }
        if threads.is_empty() {
            Note { text: "No threads yet." }
        } else if page > pages {
            Note { text: "There is no page {page}." }
        }
        Pages { list, page, pages }
        nav { Tags { tags: all } }
    }
}

#[component]
pub fn Title(board: String, list: List) -> Element {
    let text = match list {
        List::Front => board,
        List::Tag(tag) => format!("/ {tag} /"),
        List::Archive(month) => format!("archive {month}"),
    };
    rsx! { Heading { text } }
}

fn to_thread(thread: Id) -> Route {
    Route::Thread { thread, post: None }
}

/// What the buttons of a post need. Without the thread, there are no numbers yet.
fn judged(page: Option<&ThreadPage>, post: &Id, me: Option<Id>) -> (Score, Option<bool>, bool) {
    let score = page.and_then(|page| page.find(&post[..]));
    let own = score.is_some_and(|post| me == Some(post.author.id));
    let vote = page.and_then(|page| page.vote(&me?, post));
    (score.map(|post| post.score).unwrap_or_default(), vote, own)
}

/// `page` is `None` until the thread was read.
#[component]
fn Entry(row: Row, page: Option<ThreadPage>, me: Option<Id>) -> Element {
    let votes = use_context::<Votes>();
    let open = use_signal(|| false);
    let thread = to_thread(row.thread);
    let at = PostRef {
        post_id: row.thread,
        thread_id: row.thread,
    };
    let (score, there, own) = judged(page.as_ref(), &row.thread, me);
    let folded = votes.is_folded(&row.thread, there, &score);
    let own = own || me == Some(row.author.id);
    let buttons = rsx! { Buttons { at, score, there, own } };
    let lines = best_and_newest(&row, page.as_ref());
    rsx! {
        article {
            if folded && !open() {
                Folded { start: row.title, open, {buttons} }
            } else {
                if let Some(attachment) = row.attachment {
                    Attached { attachment, to: thread.clone() }
                }
                h2 { Go { to: thread.clone(), class: "plain", "{row.title}" } }
                p { class: "excerpt", Go { to: thread.clone(), class: "plain", "{row.excerpt}" } }
                p { class: "meta",
                    "posted "
                    Time { at: row.posted }
                    " with "
                    Go { to: thread, "{posts(row.posts)}" }
                    " "
                    {buttons}
                    " "
                    span { class: "tags", Tags { tags: row.tags } }
                    if folded {
                        " "
                        Fold { open }
                    }
                }
            }
            for line in lines {
                Reply {
                    key: "{hex(&line.post[..])}",
                    judged: judged(page.as_ref(), &line.post, me),
                    thread: row.thread,
                    line,
                }
            }
        }
    }
}

/// `judged` is the score, the vote of the reader, and whether they wrote it.
#[component]
fn Reply(line: Line, thread: Id, judged: (Score, Option<bool>, bool)) -> Element {
    let votes = use_context::<Votes>();
    let open = use_signal(|| false);
    let (score, there, own) = judged;
    let at = PostRef {
        post_id: line.post,
        thread_id: thread,
    };
    let folded = votes.is_folded(&line.post, there, &score);
    let buttons = rsx! { Buttons { at, score, there, own } };
    rsx! {
        div { class: "reply",
            if folded && !open() {
                Folded { start: line.text, open, {buttons} }
            } else {
                Go { to: Route::to_post(&at), class: "plain", "{line.text}" }
                p { class: "meta",
                    Time { at: line.posted }
                    " "
                    {buttons}
                    if folded {
                        " "
                        Fold { open }
                    }
                }
            }
        }
    }
}

/// A line of the archive.
#[component]
fn Old(row: Row) -> Element {
    rsx! {
        article { class: "old",
            h2 { Go { to: to_thread(row.thread), class: "plain", "{row.title}" } }
            p { class: "meta",
                Time { at: row.posted }
                " by "
                By { author: row.author }
                " "
                span { class: "tags", Tags { tags: row.tags } }
            }
        }
    }
}

/// The word "freechan", with an "e" for each page.
#[component]
fn Pages(list: List, page: usize, pages: usize) -> Element {
    if pages < 2 {
        return rsx! {};
    }
    rsx! {
        nav { class: "pages", "aria-label": "Pages",
            "fr"
            for number in 1..=pages {
                if number == page {
                    span { "aria-current": "page", title: "page {number}", "e" }
                } else {
                    Go { to: Route::List { list: list.clone(), page: number },
                        span { title: "page {number}", "e" }
                    }
                }
            }
            "chan"
        }
    }
}
