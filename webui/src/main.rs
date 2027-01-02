//! Shows a board in the browser. What to show is worked out in the client.

mod attachment;
mod compose;
mod hover;
mod keep;
mod list;
mod login;
mod member;
mod place;
mod preview;
mod reader;
mod thread;
mod version;
mod vote;

use dioxus::prelude::*;
use freechan_client::{known, Board, List, Route};
use reader::{Lookup, Shown, Want};
use std::{cell::RefCell, collections::HashMap};

fn main() {
    dioxus::launch(App);
}

fn window() -> web_sys::Window {
    web_sys::window().expect("this only runs in a browser")
}

fn server() -> String {
    window().location().origin().unwrap_or_default()
}

thread_local! {
    static CODES: RefCell<HashMap<&'static str, Vec<u8>>> = RefCell::default();
}

/// The built contract with this name, to make new boxes from.
async fn code(program: &'static str) -> Result<Vec<u8>, String> {
    if let Some(code) = CODES.with_borrow(|codes| codes.get(program).cloned()) {
        return Ok(code);
    }
    let file = format!("{}/{program}.wasm", version::build());
    let code = attachment::fetch(&file).await?;
    CODES.with_borrow_mut(|codes| codes.insert(program, code.clone()));
    Ok(code)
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
    use_context_provider(|| shown);
    use_context_provider(|| board.clone());
    vote::Votes::provide();
    compose::Session::provide();
    keep::Keeping::provide(shown);
    keep::keep_pages(board.clone(), shown);
    let wrong = use_signal(Default::default);
    use_context_provider(|| attachment::Wrong(wrong));
    let reader = {
        let board = board.clone();
        use_coroutine(move |wanted| reader::follow(board.clone(), wanted, shown))
    };
    let hover = hover::Hover::new();
    let route = place::follow(shown, reader, hover);
    use_future(place::show_logo);
    use_effect({
        let name = name.clone();
        move || place::name_tab(&name, route, shown)
    });
    let session = use_context::<compose::Session>();
    let member = use_memo(move || session.member.read().as_ref().map(|pass| pass.member));
    use_effect(move || {
        if let Some(member) = member() {
            reader.send(Want::Fill(member));
        }
    });

    let page = match &*route.read() {
        Some(Route::List { list, page }) => match shown.lists.read().get(list) {
            Some(Lookup::Missing) if *list == List::Front => {
                rsx! { Heading { text: name.clone() } Note { text: "Freenet cannot find this board." } }
            }
            None | Some(Lookup::Reading) => rsx! {
                list::Title { board: name.clone(), list: list.clone() }
                Note { text: "Loading threads ..." }
            },
            Some(found) => rsx! {
                list::Threads {
                    board: board.clone(),
                    list: list.clone(),
                    found: match found {
                        Lookup::Found(found) => Some(found.clone()),
                        _ => None,
                    },
                    page: *page,
                }
            },
        },
        Some(Route::Member {
            member,
            replies,
            page,
        }) => rsx! {
            member::Member { board: board.clone(), member: *member, replies: *replies, page: *page }
        },
        Some(Route::New) => {
            rsx! { Heading { text: "New thread" } compose::Compose { board: board.clone() } }
        }
        Some(Route::Thread { thread, post }) => match shown.threads.read().get(thread) {
            Some(Lookup::Found(found)) => rsx! {
                thread::Thread { board: board.clone(), thread: *thread, page: found.clone(), wanted: *post }
            },
            Some(Lookup::Missing) => rsx! { Heading { text: "Thread not found" }
                Note { text: "Perhaps nobody keeps this thread any more. Or it has not reached your node yet, or the link is wrong." }
            },
            _ => rsx! { Searching {} },
        },
        None => rsx! { Heading { text: "There is no such page" } },
    };
    rsx! {
        header {
            Logo { name: name.clone() }
            if *shown.lost.read() {
                p { role: "status", "No connection to Freenet. Trying again ..." }
            }
            nav { class: "top",
                Live { shown }
                login::Login { board }
            }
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
                Logo { name }
            }
        }
        version::Newer { shown }
        hover::HoverBox { shown }
    }
}

#[component]
fn Logo(name: String) -> Element {
    rsx! {
        Go { to: Route::FRONT,
            img { src: "logo.png", alt: "{name}, front page" }
        }
    }
}

/// Turns off and on that new posts appear by themselves.
#[component]
fn Live(mut shown: Shown) -> Element {
    let reader = use_coroutine_handle::<Want>();
    let live = *shown.live.read();
    rsx! {
        button {
            title: "Whether new posts appear by themselves",
            "aria-pressed": live,
            onclick: move |_| {
                shown.live.set(!live);
                reader.send(Want::Again);
            },
            if live { "Live:on" } else { "Live:off" }
        }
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

/// While a thread loads. Freenet needs a minute to give up on one that nobody has.
#[component]
fn Searching() -> Element {
    let mut long = use_signal(|| false);
    use_future(move || async move {
        gloo_timers::future::TimeoutFuture::new(5000).await;
        long.set(true);
    });
    let text = match long() {
        false => "Loading the thread ...",
        true => "Your node does not have this thread. Freenet is looking for it, which can take a minute ...",
    };
    rsx! { Note { text } }
}

/// A link inside the board. Without the mark, Freenet's page wrapper takes the click for
/// leaving the page, and closes our connection.
#[component]
fn Go(to: Route, #[props(default)] class: String, children: Element) -> Element {
    let link = to.to_string();
    // The browser does nothing when the address stays the same. Start at the top then.
    let again = {
        let link = link.clone();
        move |_| {
            if window().location().hash().is_ok_and(|here| here == link) {
                window().scroll_to_with_x_and_y(0.0, 0.0);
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

/// `/ general / craft /`, with a link to the page of each. Shows only the tags of the board.
#[component]
fn Tags(tags: Vec<String>) -> Element {
    let shown = use_context::<Shown>();
    rsx! {
        "/"
        for tag in known(&tags, &shown.tags()) {
            " "
            Go { to: Route::List { list: List::Tag(tag.clone()), page: 1 }, "{tag}" }
            " /"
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
