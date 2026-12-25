//! The page of a thread.

use crate::{hover::PostLink, image::Image, Go, Heading, Note, Tags, Time, Web};
use dioxus::prelude::*;
use freechan_client::{hex, name, short, Body, Id, Piece, Route, TextLine, ThreadPage};

/// A longer post is folded.
const LINES: usize = 40;

/// `wanted` is the start of the ID of the post that the link named.
#[component]
pub fn Thread(page: ThreadPage, wanted: Option<[u8; 8]>) -> Element {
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
            Post { key: "{hex(&post.at.post_id)}", wanted: found == Some(post.at), post }
        }
        if page.closed {
            Note { text: "This thread is closed." }
        }
    }
}

#[component]
pub fn Post(
    post: freechan_client::Post,
    #[props(default)] wanted: bool,
    #[props(default)] preview: bool,
) -> Element {
    let mut whole = use_signal(|| false);
    let lines = if whole() { usize::MAX } else { LINES };
    // An ID may be on the page only once.
    let id = (!preview).then(|| hex(&post.at.post_id[..8]));
    rsx! {
        article {
            id,
            class: if wanted { "post wanted" } else { "post" },
            p { class: "meta",
                Author { member: post.author }
                " "
                Go { to: Route::to_post(&post.at), "#{short(&post.at.post_id)}" }
                " "
                Time { at: post.posted }
            }
            match post.body {
                Body::Hidden(reason) => rsx! { Note { text: "Hidden by the admin: {reason}" } },
                Body::Shown { text, image } => rsx! {
                    if let Some(media) = image {
                        Image { media, grows: true }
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

#[component]
pub fn Author(member: Id) -> Element {
    rsx! {
        span { class: "author", style: "background: {color(&member)}", "{name(&member)}" }
    }
}

/// A light color for each member, so that dark text on it can always be read.
fn color(author: &Id) -> String {
    let light = |c: u8| 160 + c as u16 * 95 / 255;
    let [r, g, b] = [author[0], author[1], author[2]].map(light);
    format!("rgb({r} {g} {b})")
}
