//! The lists of threads: the front page, the page of a tag, and a month of the archive.

use crate::{attachment::Attached, compose::Session, thread::By, Go, Heading, Note, Tags, Time};
use dioxus::prelude::*;
use freechan_client::{hex, posts, Board, List, Listing, Route, Row};
use freechan_common::v2::PostRef;

const THREADS_ON_A_PAGE: usize = 40;

/// `found` is `None` if the box does not exist: then nobody has put a thread in it.
#[component]
pub fn Threads(board: Board, list: List, found: Option<Listing>, page: usize) -> Element {
    let shown = use_context::<crate::reader::Shown>();
    let session = use_context::<Session>();
    let threads = found.unwrap_or_default().threads;
    let skip = THREADS_ON_A_PAGE.saturating_mul(page - 1);
    let pages = threads.len().div_ceil(THREADS_ON_A_PAGE);
    let here = threads.iter().skip(skip).take(THREADS_ON_A_PAGE).cloned();
    let all = shown.tags().into_iter().map(|(tag, _)| tag).collect();
    let months = board.months(crate::now());
    rsx! {
        Title { board: board.name.clone(), list: list.clone() }
        if let List::Archive(_) = list {
            p { class: "meta months",
                "/"
                for month in months.iter().copied() {
                    " "
                    Go { to: Route::List { list: List::Archive(month), page: 1 }, "{month}" }
                    " /"
                }
            }
            for row in here {
                Old { key: "{hex(&row.thread)}", row }
            }
        } else {
            if session.member.read().is_some() {
                p { class: "new", Go { to: Route::New, "+ new thread" } }
            }
            for row in here {
                Entry { key: "{hex(&row.thread)}", row }
            }
        }
        if threads.is_empty() {
            Note { text: "No threads yet." }
        } else if page > pages {
            Note { text: "There is no page {page}." }
        }
        Pages { list, page, pages }
        nav {
            Tags { tags: all }
            if let Some(month) = months.first() {
                " "
                Go { to: Route::List { list: List::Archive(*month), page: 1 }, "archive" }
            }
        }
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

fn to_thread(thread: [u8; 32]) -> Route {
    Route::Thread { thread, post: None }
}

#[component]
fn Entry(row: Row) -> Element {
    let thread = to_thread(row.thread);
    let to_line = |post_id| {
        Route::to_post(&PostRef {
            post_id,
            thread_id: row.thread,
        })
    };
    rsx! {
        article {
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
                span { class: "tags", Tags { tags: row.tags } }
            }
            for line in row.newest {
                p { class: "reply",
                    Go { to: to_line(line.post), class: "plain", "{line.text}" }
                    Time { at: line.posted }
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
