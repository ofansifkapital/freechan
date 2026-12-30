//! Notices a newer webUI while the page is open, and offers to load it. After a move, a page that
//! was opened before it still writes to the old boxes.

use crate::{attachment::fetch, compose::Session, keep::Keeping, reader::Shown, window};
use dioxus::prelude::*;
use freenet_stdlib::prelude::ContractInstanceId;
use gloo_timers::future::TimeoutFuture;
use js_sys::Reflect;

/// Seconds until a page that somebody looks at loads again.
const COUNTDOWN: u32 = 15;
/// Seconds until one that nobody looks at does. Not all of them at the same moment.
const HIDDEN: f64 = 30.0;
const SPREAD: f64 = 90.0;
/// Seconds between looks at what the node serves. It can serve the old webUI for 30 s more.
const LOOKS: [u32; 4] = [0, 10, 25, 10];

/// Each build is in a folder of its own, so that a browser never mixes it with another.
pub fn build() -> String {
    let document = window().document();
    let board = document.and_then(|d| d.get_element_by_id("board"));
    let build = board.and_then(|e| e.get_attribute(ATTRIBUTE));
    build.unwrap_or_default()
}

const ATTRIBUTE: &str = "data-build";

/// The box that this page came from.
pub fn own_box() -> Option<ContractInstanceId> {
    let path = window().location().pathname().ok()?;
    let mut parts = path.split('/').skip_while(|part| *part != "web");
    ContractInstanceId::from_base58(parts.nth(1)?).ok()
}

/// Whether the node serves another webUI than this one. So loading the page again always helps.
async fn is_newer_there() -> bool {
    let Ok(page) = fetch("index.html").await else {
        return false;
    };
    let page = String::from_utf8_lossy(&page);
    let there = page
        .split_once(&format!("{ATTRIBUTE}=\""))
        .and_then(|(_, rest)| rest.split_once('"'));
    there.is_some_and(|(there, _)| there != build())
}

/// Freenet's page wrapper loads the page. Pages in it may not do that themselves.
fn load_again() {
    let location = window().location();
    let part = |part: Result<String, _>| part.unwrap_or_default();
    // Says what was replaced. If that is what comes back, the page must not try for ever.
    let address = format!(
        "{}?__sandbox=1&{REPLACED}={}{}",
        part(location.pathname()),
        build(),
        part(location.hash())
    );
    let wrapper = window().parent().ok().flatten();
    let wrapper = wrapper.filter(|w| *w != window());
    let Some(wrapper) = wrapper else {
        let _ = location.replace(&address);
        return;
    };
    let message = js_sys::Object::new();
    for (key, value) in [
        ("__freenet_shell__", true.into()),
        ("type", "navigate".into()),
        ("href", address.into()),
    ] {
        let _ = Reflect::set(&message, &key.into(), &value);
    }
    let _ = wrapper.post_message(&message, "*");
}

const REPLACED: &str = "replaced";

/// Loading the page again could lose something.
fn is_busy(session: Session, keeping: Keeping, shown: Shown) -> bool {
    let document = window().document();
    let dialog = document.and_then(|d| d.query_selector("dialog").ok().flatten());
    let on_its_way = session.busy() || keeping.is_changing();
    session.is_writing() || on_its_way || dialog.is_some() || *shown.lost.peek()
}

#[component]
pub fn Newer(shown: Shown) -> Element {
    let (session, keeping) = (use_context::<Session>(), use_context::<Keeping>());
    let mut newer = use_signal(|| false);
    let mut left = use_signal(|| None::<u32>);
    let mut later = use_signal(|| false);
    let failed = use_hook(|| {
        let address = window().location().search().unwrap_or_default();
        address.contains(&format!("{REPLACED}={}", build()))
    });
    // Starts again with each new answer.
    let _look = use_resource(move || async move {
        if *shown.versions.read() == 0 {
            return;
        }
        for wait in LOOKS {
            TimeoutFuture::new(wait * 1000).await;
            if is_newer_there().await {
                newer.set(true);
                return;
            }
        }
    });
    use_future(move || async move {
        let hidden_for = 1000.0 * (HIDDEN + js_sys::Math::random() * SPREAD);
        let mut since = None;
        loop {
            TimeoutFuture::new(1000).await;
            if !*newer.peek() {
                continue;
            }
            let hidden = window().document().is_some_and(|d| d.hidden());
            let next = if failed || is_busy(session, keeping, shown) || (*later.peek() && !hidden) {
                since = None;
                None
            } else if hidden {
                // By the clock: after 5 minutes, browsers wake a hidden page only once a minute.
                let now = js_sys::Date::now();
                (now - *since.get_or_insert(now) >= hidden_for).then_some(0)
            } else {
                since = None;
                Some(left.peek().map_or(COUNTDOWN, |left| left.saturating_sub(1)))
            };
            if *left.peek() != next {
                left.set(next);
            }
            if next == Some(0) {
                return load_again();
            }
        }
    });
    if !newer() {
        return rsx! {};
    }
    rsx! {
        section { class: "newer", "aria-label": "New version",
            if let Some(left) = left() {
                "There is a new version. Loading it in {left} s ..."
            } else if session.is_writing() {
                "There is a new version, please reload. What you are writing is lost then."
            } else {
                "There is a new version, please reload."
            }
            button { onclick: move |_| load_again(), "Reload" }
            if left().is_some() {
                button {
                    onclick: move |_| {
                        later.set(true);
                        left.set(None);
                    },
                    "Not now"
                }
            }
        }
    }
}
