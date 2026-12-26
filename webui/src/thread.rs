//! The page of a thread.

use crate::attachment::{Attached, FileLink};
use crate::compose::{Compose, Session};
use crate::{hover::PostLink, Go, Heading, Note, Tags, Time, Web};
use dioxus::prelude::*;
use freechan_client::{
    hex, name, short, Author, Board, Body, Id, Piece, Route, TextLine, ThreadPage,
};

/// A longer post is folded.
const LINES: usize = 40;

/// `wanted` is the start of the ID of the post that the link named.
#[component]
pub fn Thread(board: Board, thread: Id, page: ThreadPage, wanted: Option<[u8; 8]>) -> Element {
    let session = use_context::<Session>();
    let found = wanted
        .and_then(|wanted| page.find(&wanted))
        .map(|post| post.at);
    let missing = wanted.is_some() && found.is_none();
    let title = page.title.unwrap_or("Hidden thread".into());
    rsx! {
        Heading { text: title }
        p { class: "meta", Tags { tags: page.tags } }
        if missing {
            Note { text: "Post not found. It may have been removed, or it has not reached your node yet." }
        }
        for post in page.posts {
            Post {
                key: "{hex(&post.at.post_id)}",
                wanted: found == Some(post.at),
                answers: !page.closed && session.member.read().is_some(),
                post,
            }
        }
        if page.closed {
            Note { text: "This thread is closed." }
        } else if session.member.read().is_some() {
            Compose { board, thread }
        }
    }
}

#[component]
pub fn Post(
    post: freechan_client::Post,
    #[props(default)] wanted: bool,
    #[props(default)] preview: bool,
    /// Whether the reader can answer it.
    #[props(default)]
    answers: bool,
) -> Element {
    let session = use_context::<Session>();
    let mut whole = use_signal(|| false);
    let lines = if whole() { usize::MAX } else { LINES };
    // An ID may be on the page only once.
    let id = (!preview).then(|| hex(&post.at.post_id[..8]));
    rsx! {
        article {
            id,
            class: if wanted { "post wanted" } else { "post" },
            p { class: "meta",
                By { author: post.author }
                " "
                Go { to: Route::to_post(&post.at), "#{short(&post.at.post_id)}" }
                " "
                Time { at: post.posted }
                if answers {
                    " "
                    button { onclick: move |_| session.quote(&post.at), "reply" }
                }
            }
            match post.body {
                Body::Hidden(reason) => rsx! { Note { text: "Hidden by the admin: {reason}" } },
                Body::Shown { text, attachment } => rsx! {
                    if let Some(attachment) = attachment {
                        if attachment.preview.is_some() {
                            p { class: "meta", FileLink { file: attachment.file.clone() } }
                        }
                        Attached { attachment }
                    }
                    div { class: "text",
                        for line in text.iter().take(lines).cloned() {
                            Line { line }
                        }
                        if text.len() > lines {
                            button { onclick: move |_| whole.set(true), "Show all {text.len()} lines" }
                        }
                    }
                },
            }
            if !preview && !post.quoted_by.is_empty() {
                p { class: "meta",
                    "referenced by:"
                    for quoting in post.quoted_by {
                        " "
                        PostLink { to: quoting, text: ">>{short(&quoting.post_id)}" }
                    }
                }
            }
        }
    }
}

#[component]
fn Line(line: TextLine) -> Element {
    rsx! {
        p { class: if line.quote { "quote" },
            for piece in line.pieces {
                match piece {
                    Piece::Text(text) => rsx! { "{text}" },
                    Piece::Web(address) => rsx! {
                        Web { address: address.clone(), "{address}" }
                    },
                    Piece::Post(text, post) => rsx! {
                        PostLink { to: post, text }
                    },
                }
            }
        }
    }
}

/// The name of a member. The one that is worked out from their key always shows, because
/// anyone can choose a name that someone else has.
#[component]
pub fn By(author: Author) -> Element {
    let own = name(&author.id);
    let since = author.since.and_then(freechan_client::day);
    let since = since.map_or(String::new(), |day| format!(", has this key since {day}"));
    rsx! {
        span { class: "by", title: "{own}{since}",
            span { class: "author", style: "background: {color(&author.id)}",
                {author.nickname.clone().unwrap_or(own.clone())}
            }
            if author.nickname.is_some() {
                span { class: "own", " ({own})" }
            }
        }
    }
}

/// A light color for each member, so that dark text on it can always be read.
fn color(author: &Id) -> String {
    let light = |c: u8| 160 + c as u16 * 95 / 255;
    let [r, g, b] = [author[0], author[1], author[2]].map(light);
    format!("rgb({r} {g} {b})")
}
