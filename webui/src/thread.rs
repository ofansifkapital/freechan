//! The page of a thread.

use crate::{image::Image, Go, Heading, Note, Tags, Time};
use dioxus::prelude::*;
use freechan_client::{hex, short, Body, Piece, Route, TextLine, ThreadPage};

/// `wanted` is the start of the ID of the post that the link named.
#[component]
pub fn Thread(page: ThreadPage, wanted: Option<[u8; 8]>) -> Element {
    let is_wanted =
        |post: &freechan_client::Post| wanted.is_some_and(|w| post.at.post_id[..8] == w);
    let missing = wanted.is_some() && !page.posts.iter().any(is_wanted);
    let title = if page.title.is_empty() {
        "Hidden thread".into()
    } else {
        page.title
    };
    rsx! {
        Heading { text: title }
        p { class: "meta", Tags { tags: page.tags } }
        if missing {
            Note { text: "Post not found. It may have been removed, or it has not reached your node yet." }
        }
        for post in page.posts {
            Post { key: "{hex(&post.at.post_id)}", wanted: is_wanted(&post), post }
        }
        if page.closed {
            Note { text: "This thread is closed." }
        }
    }
}

#[component]
fn Post(post: freechan_client::Post, wanted: bool) -> Element {
    rsx! {
        article {
            id: "{hex(&post.at.post_id[..8])}",
            class: if wanted { "post wanted" } else { "post" },
            p { class: "meta",
                span { class: "author", style: "background: {color(&post.author)}",
                    "anon_{short(&post.author)}"
                }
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
                        for line in text {
                            Line { line }
                        }
                    }
                },
            }
            if !post.quoted_by.is_empty() {
                p { class: "meta",
                    "referenced by:"
                    for quoting in post.quoted_by {
                        " "
                        Go { to: Route::to_post(&quoting), ">>{short(&quoting.post_id)}" }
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
                        a { href: "{address}", target: "_blank", rel: "noopener noreferrer", "{address}" }
                    },
                    Piece::Post(text, post) => rsx! {
                        Go { to: Route::to_post(&post), "{text}" }
                    },
                }
            }
        }
    }
}

/// A light color for each member, so that dark text on it can always be read.
fn color(author: &[u8; 32]) -> String {
    let light = |c: u8| 160 + c as u16 * 95 / 255;
    let [r, g, b] = [author[0], author[1], author[2]].map(light);
    format!("rgb({r} {g} {b})")
}
