//! Shows a board in the browser. What to show is worked out in the client.

mod image;

use dioxus::prelude::*;
use freechan_client::{ago, front_page, posts, Board, FrontPage, Node, Row};
use freechan_index::ModeState;

fn main() {
    dioxus::launch(App);
}

fn window() -> web_sys::Window {
    web_sys::window().expect("this only runs in a browser")
}

fn now() -> i64 {
    (js_sys::Date::now() / 1000.0) as i64
}

fn board() -> Result<Board, String> {
    let element = window()
        .document()
        .and_then(|d| d.get_element_by_id("board"));
    let json = element.and_then(|e| e.text_content()).unwrap_or_default();
    Board::from_json(&json)
}

async fn read_front_page(board: Board) -> Result<FrontPage, String> {
    let host = window().location().host().map_err(|e| format!("{e:?}"))?;
    let mut node = Node::connect(&host).await?;
    match node.read(board.front_page().id()).await? {
        Some(ModeState::Index(index)) => Ok(front_page(&index)),
        _ => Err("Freenet cannot find this board.".into()),
    }
}

#[component]
fn App() -> Element {
    let board = use_hook(board);
    let name = board.as_ref().map_or("freechan", |b| &b.name).to_string();
    let page = use_resource(move || {
        let board = board.clone();
        async move { read_front_page(board?).await }
    });
    rsx! {
        header {
            a { href: "#", "data-freenet-no-intercept": "true",
                img { src: "logo.png", alt: "{name}, front page" }
            }
        }
        main {
            h1 { "{name}" }
            match &*page.read() {
                None => rsx! { p { class: "note", "Loading threads ..." } },
                Some(Err(why)) => rsx! { p { class: "note", "{why}" } },
                Some(Ok(page)) => rsx! {
                    for row in page.threads.iter().take(40) {
                        Thread { key: "{bs58::encode(row.thread).into_string()}", row: row.clone() }
                    }
                    nav { Tags { tags: page.tags.iter().map(|(tag, _)| tag.clone()).collect::<Vec<_>>() } }
                },
            }
            footer { "an instance of freechan, free software" }
        }
    }
}

#[component]
fn Thread(row: Row) -> Element {
    rsx! {
        article {
            if let Some(media) = row.image {
                image::Image { media }
            }
            h2 { "{row.title}" }
            p { class: "excerpt", "{row.excerpt}" }
            p { class: "meta",
                "posted {ago(row.posted, now())} with {posts(row.posts)}"
                span { class: "tags", Tags { tags: row.tags } }
            }
            for line in row.newest {
                p { class: "reply",
                    "{line.text}"
                    time { "{ago(line.posted, now())}" }
                }
            }
        }
    }
}

/// `/ general / craft /`
#[component]
fn Tags(tags: Vec<String>) -> Element {
    rsx! {
        "/"
        for tag in tags {
            " {tag} /"
        }
    }
}
