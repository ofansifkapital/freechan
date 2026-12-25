//! The front page.

use crate::{image::Image, Go, Heading, Note, Tags, Time};
use dioxus::prelude::*;
use freechan_client::{hex, posts, FrontPage, Route, Row};
use freechan_common::v2::PostRef;

const THREADS_ON_A_PAGE: usize = 40;

#[component]
pub fn Front(name: String, front: FrontPage, page: usize) -> Element {
    let skip = THREADS_ON_A_PAGE.saturating_mul(page - 1);
    let pages = front.threads.len().div_ceil(THREADS_ON_A_PAGE);
    let tags: Vec<String> = front.tags.iter().map(|(tag, _)| tag.clone()).collect();
    rsx! {
        Heading { text: name }
        for row in front.threads.iter().skip(skip).take(THREADS_ON_A_PAGE) {
            Entry { key: "{hex(&row.thread)}", row: row.clone() }
        }
        if front.threads.is_empty() {
            Note { text: "No threads yet." }
        } else if page > pages {
            Note { text: "There is no page {page}." }
        }
        Pages { page, pages }
        nav { Tags { tags } }
    }
}

#[component]
fn Entry(row: Row) -> Element {
    let thread = Route::Thread {
        thread: row.thread,
        post: None,
    };
    let to_line = |post_id| {
        Route::to_post(&PostRef {
            post_id,
            thread_id: row.thread,
        })
    };
    rsx! {
        article {
            if let Some(media) = row.image {
                Go { to: thread.clone(), Image { media } }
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

/// The word "freechan", with an "e" for each page.
#[component]
fn Pages(page: usize, pages: usize) -> Element {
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
                    Go { to: Route::Front { page: number },
                        span { title: "page {number}", "e" }
                    }
                }
            }
            "chan"
        }
    }
}
