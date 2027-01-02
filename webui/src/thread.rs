//! The page of a thread.

use crate::attachment::{Attached, FileLink};
use crate::compose::{Compose, Session};
use crate::keep::{Choice, Keep};
use crate::vote::{Buttons, Fold, Folded, Votes};
use crate::{hover::PostLink, Go, Heading, Note, Tags, Time, Web};
use dioxus::prelude::*;
use freechan_client::{
    hex, long, name, short, Author, Board, Body, Id, Piece, Route, TextLine, ThreadPage,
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
    let me = session.member.read().as_ref().map(|pass| pass.member);
    let vote = |post: &Id| page.vote(&me?, post);
    let title = page.title.clone().unwrap_or("Hidden thread".into());
    let files: Vec<_> = page.attachments().cloned().collect();
    rsx! {
        Heading { text: title }
        p { class: "meta",
            Tags { tags: page.tags.clone() }
            Keep { board: board.clone(), what: Choice::Thread(thread), files }
        }
        if missing {
            Note { text: "Post not found. It may have been removed, or it has not reached your node yet." }
        }
        for post in page.posts.iter().cloned() {
            Post {
                key: "{hex(&post.at.post_id[..])}",
                wanted: found == Some(post.at),
                answers: page.over.is_none() && me.is_some(),
                own: me == Some(post.author.id),
                vote: vote(&post.at.post_id),
                post,
            }
        }
        if let Some(over) = &page.over {
            Note { text: over }
        } else if me.is_some() {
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
    #[props(default)] own: bool,
    /// That of the reader.
    #[props(default)]
    vote: Option<bool>,
) -> Element {
    let session = use_context::<Session>();
    let votes = use_context::<Votes>();
    let mut whole = use_signal(|| false);
    let open = use_signal(|| false);
    let (at, score, hidden) = (post.at, post.score, matches!(post.body, Body::Hidden(_)));
    let folded = !hidden && votes.is_folded(&at.post_id, vote, &score);
    let buttons = rsx! {
        if !preview && !hidden {
            Buttons { at, score, there: vote, own }
        }
    };
    let lines = if whole() { usize::MAX } else { LINES };
    // An ID may be on the page only once.
    let id = (!preview).then(|| long(&post.at.post_id));
    let class = if wanted { "post wanted" } else { "post" };
    let names = if answers { post.names() } else { vec![] };
    if folded && !open() {
        return rsx! {
            article { id, class, Folded { start: post.start, open, {buttons} } }
        };
    }
    rsx! {
        article {
            id,
            class,
            p { class: "meta",
                {buttons}
                Go {
                    to: Route::Member { member: post.author.id, replies: false, page: 1 },
                    class: "plain",
                    By { author: post.author }
                }
                " "
                Go { to: Route::to_post(&post.at), "#{short(&post.at.post_id)}" }
                " "
                Time { at: post.posted }
                if answers {
                    " "
                    button { onclick: move |_| session.quote(&post.at, &names), "reply" }
                }
            }
            match post.body {
                Body::Hidden(reason) => rsx! { Note { text: "Hidden by the admin: {reason}" } },
                Body::Shown { text, attachment } => rsx! {
                    if let Some(attachment) = attachment {
                        p { class: "meta", FileLink { file: attachment.file.clone() } }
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
            if folded {
                p { class: "meta", Fold { open } }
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
                    Piece::Post(_, post) => rsx! {
                        PostLink { to: post, text: ">>{short(&post.post_id)}" }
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
    let since = freechan_client::day(author.since)
        .map_or(String::new(), |day| format!(", has this key since {day}"));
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
