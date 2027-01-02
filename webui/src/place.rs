//! Where the reader is: the address in the address bar, and the place on the page.

use crate::attachment::fetch;
use crate::hover::Hover;
use crate::reader::{Lookup, Shown, Want};
use crate::window;
use dioxus::prelude::*;
use freechan_client::{hex, Route};
use js_sys::Reflect;
use wasm_bindgen::{closure::Closure, JsCast, JsValue};

/// Follows the address, and has the reader read each new page.
pub fn follow(shown: Shown, reader: Coroutine<Want>, hover: Hover) -> Signal<Option<Route>> {
    let mut route = use_signal(current);
    let mut arrived = use_signal(|| true);
    // The list that was left, and the place on it.
    let mut left = use_signal(|| (None, 0.0));

    use_hook(|| {
        // The browser would move the page before the new one is there.
        if let Ok(history) = window().history() {
            let _ = history.set_scroll_restoration(web_sys::ScrollRestoration::Manual);
        }
        tell_address();
        if let Some(route) = current() {
            reader.send(Want::Page(route));
        }
        listen("hashchange", move |_| {
            if let Some(Route::List { .. } | Route::Member { .. }) = &*route.peek() {
                left.set((
                    route.peek().clone(),
                    window().scroll_y().unwrap_or_default(),
                ));
            }
            tell_address();
            let next = current();
            if let Some(next) = next.clone() {
                shown.expect(&next);
                reader.send(Want::Page(next));
            }
            hover.close();
            route.set(next);
            arrived.set(true);
        });
        // The wrapper says when someone changes the address in the address bar.
        listen("message", |event| {
            let Some(event) = event.dyn_ref::<web_sys::MessageEvent>() else {
                return;
            };
            let (data, get) = (event.data(), |key: &str| {
                Reflect::get(&event.data(), &key.into()).ok()
            });
            let from_wrapper = data.is_object()
                && get("__freenet_shell__") == Some(JsValue::TRUE)
                && get("type") == Some("hash".into());
            if let Some(hash) = get("hash").filter(|_| from_wrapper) {
                // The wrapper has its entry in the history already.
                let _ = window()
                    .location()
                    .replace(&hash.as_string().unwrap_or_default());
            }
        });
    });

    // Once the page is there, go to the right place on it.
    use_effect(move || {
        let before = || {
            let (left, place) = &*left.peek();
            (None, if *left == *route.read() { *place } else { 0.0 })
        };
        let (post, down) = match &*route.read() {
            Some(Route::List { list, .. })
                if matches!(shown.lists.read().get(list), Some(Lookup::Found(_))) =>
            {
                before()
            }
            Some(Route::Member { member, .. })
                if matches!(shown.members.read().get(member), Some(Lookup::Found(_))) =>
            {
                before()
            }
            Some(Route::Thread { thread, post })
                if matches!(shown.threads.read().get(thread), Some(Lookup::Found(_))) =>
            {
                (*post, 0.0)
            }
            _ => return,
        };
        if !*arrived.peek() {
            return;
        }
        arrived.set(false);
        let document = window().document();
        match document
            .zip(post)
            .and_then(|(d, post)| d.get_element_by_id(&hex(&post)))
        {
            Some(post) => post.scroll_into_view(),
            None => window().scroll_to_with_x_and_y(0.0, down),
        }
    });
    route
}

fn current() -> Option<Route> {
    Route::parse(&window().location().hash().unwrap_or_default())
}

/// The address bar belongs to Freenet's page wrapper. It needs our address to come back to
/// the same page after a reload.
fn tell_address() {
    let hash = window().location().hash().unwrap_or_default();
    tell_wrapper("hash", "hash", if hash.is_empty() { "#/" } else { &hash });
}

/// The tab belongs to the wrapper too, which copies our title. A bookmark takes its name from there.
pub fn name_tab(board: &str, route: Signal<Option<Route>>, shown: Shown) {
    let title = match &*route.read() {
        Some(Route::Thread { thread, .. }) => shown.thread(*thread).and_then(|page| page.title),
        _ => None,
    };
    let text = title.map_or(board.into(), |title| format!("{board} - {title}"));
    if let Some(document) = window().document().filter(|d| d.title() != text) {
        document.set_title(&text);
    }
}

/// The wrapper takes an icon only as an address that holds the picture.
pub async fn show_logo() {
    let Ok(logo) = fetch("logo.png").await else {
        return;
    };
    let logo: String = logo.into_iter().map(char::from).collect();
    if let Ok(logo) = window().btoa(&logo) {
        tell_wrapper("favicon", "href", &format!("data:image/png;base64,{logo}"));
    }
}

/// Says whether there is a wrapper to hear it.
pub fn tell_wrapper(kind: &str, name: &str, value: &str) -> bool {
    let wrapper = window().parent().ok().flatten();
    let Some(wrapper) = wrapper.filter(|w| *w != window()) else {
        return false;
    };
    let message = js_sys::Object::new();
    for (key, value) in [
        ("__freenet_shell__", JsValue::TRUE),
        ("type", kind.into()),
        (name, value.into()),
    ] {
        let _ = Reflect::set(&message, &key.into(), &value);
    }
    wrapper.post_message(&message, "*").is_ok()
}

/// For as long as the page is open.
pub fn listen(event: &str, act: impl FnMut(web_sys::Event) + 'static) {
    let act = Closure::<dyn FnMut(web_sys::Event)>::new(act);
    let _ = window().add_event_listener_with_callback(event, act.as_ref().unchecked_ref());
    act.forget();
}
