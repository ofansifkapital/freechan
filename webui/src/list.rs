//! The lists of threads: the front page, and the page of a tag.

use crate::hover::{Hoverable, Under};
use crate::vote::{Buttons, Fold, Folded, Votes};
use crate::{attachment::Attached, compose::Session, Go, Heading, Note, Tags, Time};
use dioxus::prelude::*;
use freechan_client::{
    best_and_newest, hex, posts, Board, Id, Line, List, Listing, Route, Row, Score, ThreadPage,
};
use freechan_common::v2::PostRef;

const THREADS_ON_A_PAGE: usize = 40;
/// Milliseconds until a post shows. Without them, one would jump up wherever the mouse goes.
const REST: u32 = 500;

/// The threads on this page of a list, or the replies.
pub fn on_page<T>(all: &[T], page: usize) -> impl Iterator<Item = &T> {
    let skip = THREADS_ON_A_PAGE.saturating_mul(page - 1);
    all.iter().skip(skip).take(THREADS_ON_A_PAGE)
}

/// `found` is `None` if the box does not exist: then nobody has put a thread in it.
#[component]
pub fn Threads(board: Board, list: List, found: Option<Listing>, page: usize) -> Element {
    let shown = use_context::<crate::reader::Shown>();
    let session = use_context::<Session>();
    let threads = found.unwrap_or_default().threads;
    let here = on_page(&threads, page).cloned();
    let me = session.member.read().as_ref().map(|pass| pass.member);
    let all = shown.tags().into_iter().map(|(tag, _)| tag).collect();
    rsx! {
        Title { board: board.name.clone(), list: list.clone() }
        if me.is_some() {
            p { class: "new", Go { to: Route::New, "+ new thread" } }
        }
        for row in here {
            Entry { key: "{hex(&row.thread[..])}", page: shown.thread(row.thread), row, me }
        }
        if threads.is_empty() {
            Note { text: "No threads yet." }
        }
        Pages { route: Route::List { list, page }, page, count: threads.len() }
        nav { Tags { tags: all } }
    }
}

#[component]
pub fn Title(board: String, list: List) -> Element {
    let text = match list {
        List::Front => board,
        List::Tag(tag) => format!("/ {tag} /"),
    };
    rsx! { Heading { text } }
}

fn to_thread(thread: Id) -> Route {
    Route::Thread { thread, post: None }
}

/// What the buttons of a post need. Without the thread, there are no numbers yet.
pub fn judged(page: Option<&ThreadPage>, post: &Id, me: Option<Id>) -> (Score, Option<bool>, bool) {
    let score = page.and_then(|page| page.find(&post[..]));
    let own = score.is_some_and(|post| me == Some(post.author.id));
    let vote = page.and_then(|page| page.vote(&me?, post));
    (score.map(|post| post.score).unwrap_or_default(), vote, own)
}

/// `page` is `None` until the thread was read.
#[component]
pub fn Entry(row: Row, page: Option<ThreadPage>, me: Option<Id>) -> Element {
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
    let count = row.posts.or(page.as_ref().map(|page| page.posts.len()));
    rsx! {
        article {
            if folded && !open() {
                Folded { start: row.title, open, {buttons} }
            } else {
                if let Some(attachment) = row.attachment {
                    Attached { attachment, to: thread.clone() }
                }
                h2 { Go { to: thread.clone(), class: "plain", "{row.title}" } }
                p { class: "excerpt",
                    Hoverable { under: Under::Post(at), rest: REST,
                        Go { to: thread.clone(), class: "plain", "{row.excerpt}" }
                    }
                }
                p { class: "meta",
                    "posted "
                    Time { at: row.posted }
                    if let Some(count) = count {
                        " with "
                        Go { to: thread, "{posts(count)}" }
                    }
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
pub fn Reply(line: Line, thread: Id, judged: (Score, Option<bool>, bool)) -> Element {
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
                Hoverable { under: Under::Post(at), rest: REST,
                    Go { to: Route::to_post(&at), class: "plain", "{line.text}" }
                }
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

/// The word "freechan", with an "e" for each page. `count` is the length of the whole list, and
/// `route` the page of it that is open.
#[component]
pub fn Pages(route: Route, page: usize, count: usize) -> Element {
    let pages = count.div_ceil(THREADS_ON_A_PAGE);
    rsx! {
        if count > 0 && page > pages {
            Note { text: "There is no page {page}." }
        }
        if pages > 1 {
            nav { class: "pages", "aria-label": "Pages",
                "fr"
                for number in 1..=pages {
                    if number == page {
                        span { "aria-current": "page", title: "page {number}", "e" }
                    } else {
                        Go { to: route.at_page(number),
                            span { title: "page {number}", "e" }
                        }
                    }
                }
                "chan"
            }
        }
    }
}
