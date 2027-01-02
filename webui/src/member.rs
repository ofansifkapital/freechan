//! The page of a member: the threads they started, and their replies.

use crate::keep::{Choice, Keep};
use crate::list::{judged, on_page, Entry, Pages, Reply};
use crate::reader::{Found, Lookup, Shown};
use crate::{compose::Session, thread::By, Go, Heading, Note};
use dioxus::prelude::*;
use freechan_client::{hex, Answers, Board, Id, Route};

#[component]
pub fn Member(board: Board, member: Id, replies: bool, page: usize) -> Element {
    let shown = use_context::<Shown>();
    let session = use_context::<Session>();
    let me = session.member.read().as_ref().map(|pass| pass.member);
    let found = match shown.members.read().get(&member) {
        Some(Lookup::Found(found)) => found.clone(),
        Some(Lookup::Missing) => {
            return rsx! { Heading { text: "No posts found" }
                Note { text: "Perhaps nobody keeps the posts of this member any more. Or the link is wrong." }
            }
        }
        _ => return rsx! { Note { text: "Loading posts ..." } },
    };
    let Found { profile, whole } = found;
    let to = |replies| Route::Member {
        member,
        replies,
        page: 1,
    };
    let count = match replies {
        true => profile.replies.len(),
        false => profile.threads.len(),
    };
    rsx! {
        h1 { By { author: profile.author.clone() } }
        div { class: "meta",
        nav { "aria-label": "Posts of this member",
            for (number, name) in ["threads", "replies"].into_iter().enumerate() {
                if number > 0 {
                    " / "
                }
                if replies == (number > 0) {
                    span { "aria-current": "page", "{name}" }
                } else {
                    Go { to: to(number > 0), "{name}" }
                }
            }
        }
            Keep { board, what: Choice::Member(member), files: vec![] }
        }
        if replies {
            for one in Answers::by_thread(on_page(&profile.replies, page)) {
                InThread { key: "{hex(&one.thread[..])}", one, own: me == Some(member), me }
            }
        } else {
            for row in on_page(&profile.threads, page).cloned() {
                Entry {
                    key: "{hex(&row.thread[..])}",
                    page: shown.thread(row.thread),
                    row,
                    me,
                }
            }
        }
        if !whole {
            Note { text: "Loading older posts ..." }
        } else if count == 0 {
            Note { text: if replies { "No replies yet." } else { "No threads yet." } }
        }
        Pages { route: Route::Member { member, replies, page }, page, count }
    }
}

/// A note does not hold the title of its thread, so that shows once the thread was read.
#[component]
fn InThread(one: Answers, own: bool, me: Option<Id>) -> Element {
    let shown = use_context::<Shown>();
    let page = shown.thread(one.thread);
    let missing = shown.threads.read().get(&one.thread) == Some(&Lookup::Missing);
    let title = match &page {
        Some(page) => match &page.title {
            Some(title) => format!("in thread \"{title}\":"),
            None => "in a hidden thread:".into(),
        },
        None if missing => "in a thread that was not found:".into(),
        None => "in a thread:".into(),
    };
    let to = Route::Thread {
        thread: one.thread,
        post: None,
    };
    rsx! {
        article {
            h2 { Go { to, class: "plain", "{title}" } }
            for line in one.lines {
                Reply {
                    key: "{hex(&line.post[..])}",
                    judged: {
                        let (score, vote, _) = judged(page.as_ref(), &line.post, me);
                        (score, vote, own)
                    },
                    thread: one.thread,
                    line,
                }
            }
        }
    }
}
