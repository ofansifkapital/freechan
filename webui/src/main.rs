//! Shows a board in the browser. What to show is worked out in the client.

mod front;
mod hover;
mod image;
mod login;
mod place;
mod reader;
mod thread;

use dioxus::prelude::*;
use freechan_client::{Board, Route};
use reader::{Lookup, Shown};

fn main() {
    dioxus::launch(App);
}

fn window() -> web_sys::Window {
    web_sys::window().expect("this only runs in a browser")
}

/// In seconds.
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

#[component]
fn App() -> Element {
    match use_hook(board) {
        Ok(board) => rsx! { Page { board } },
        Err(why) => rsx! { Note { text: why } },
    }
}

#[component]
fn Page(board: Board) -> Element {
    let (name, motto) = (board.name.clone(), board.motto.clone());
    let shown = Shown::new();
    let reader = {
        let board = board.clone();
        use_coroutine(move |wanted| reader::follow(board.clone(), wanted, shown))
    };
    let hover = hover::Hover::new();
    let route = place::follow(shown, reader, hover);

    let page = match &*route.read() {
        Some(Route::Front { page }) => match &*shown.front.read() {
            Lookup::Reading => {
                rsx! { Heading { text: name.clone() } Note { text: "Loading threads ..." } }
            }
            Lookup::Missing => {
                rsx! { Heading { text: name.clone() } Note { text: "Freenet cannot find this board." } }
            }
            Lookup::Found(front) => rsx! {
                front::Front { name: name.clone(), front: front.clone(), page: *page }
            },
        },
        Some(Route::Thread { thread, post }) => match shown.threads.read().get(thread) {
            Some(Lookup::Found(found)) => rsx! {
                thread::Thread { page: found.clone(), wanted: *post }
            },
            Some(Lookup::Missing) => rsx! { Heading { text: "Thread not found" }
                Note { text: "It may not have reached your node yet, or the link is wrong." }
            },
            _ => rsx! { Note { text: "Loading the thread ..." } },
        },
        None => rsx! { Heading { text: "There is no such page" } },
    };
    rsx! {
        header {
            Go { to: Route::Front { page: 1 },
                img { src: "logo.png", alt: "{name}, front page" }
            }
            if *shown.lost.read() {
                p { role: "status", "No connection to Freenet. Trying again ..." }
            }
            login::Login { board }
        }
        main {
            {page}
            footer {
                p {
                    "an instance of "
                    Web { address: "https://github.com/ofansifkapital/freechan", "freechan" }
                    ", free software"
                }
                p { "{motto}" }
            }
        }
        hover::HoverBox { shown }
    }
}

#[component]
fn Heading(text: String) -> Element {
    rsx! { h1 { "{text}" } }
}

#[component]
fn Note(text: String) -> Element {
    rsx! { p { class: "note", "{text}" } }
}

/// A link inside the board. Without the mark, Freenet's page wrapper takes the click for
/// leaving the page, and closes our connection.
#[component]
fn Go(to: Route, #[props(default)] class: String, children: Element) -> Element {
    let link = to.to_string();
    // The browser does nothing when the address stays the same.
    let again = {
        let link = link.clone();
        move |_| {
            if window().location().hash().is_ok_and(|here| here == link) {
                let change = web_sys::Event::new("hashchange").expect("every browser has events");
                let _ = window().dispatch_event(&change);
            }
        }
    };
    rsx! {
        a { class, href: link, "data-freenet-no-intercept": "true", onclick: again, {children} }
    }
}

/// A link that leaves the board. It opens in a new tab, which cannot reach back.
#[component]
fn Web(address: String, children: Element) -> Element {
    rsx! {
        a { href: "{address}", target: "_blank", rel: "noopener noreferrer", {children} }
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

/// How long ago, with the exact time in a tooltip.
#[component]
fn Time(at: i64) -> Element {
    let date = js_sys::Date::new(&(at as f64 * 1000.0).into());
    let exact = if date.get_time().is_nan() {
        String::new()
    } else {
        date.to_iso_string().into()
    };
    rsx! { time { title: exact, "{freechan_client::ago(at, now())}" } }
}
