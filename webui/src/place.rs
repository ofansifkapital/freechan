//! Where the reader is: the address in the address bar, and the place on the page.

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
    let mut front_place = use_signal(|| 0.0);

    use_hook(|| {
        // The browser would move the page before the new one is there.
        if let Ok(history) = window().history() {
            let _ = history.set_scroll_restoration(web_sys::ScrollRestoration::Manual);
        }
        tell_wrapper();
        if let Some(route) = current() {
            reader.send(Want::Page(route));
        }
        listen("hashchange", move |_| {
            if matches!(&*route.peek(), Some(Route::Front { .. })) {
                front_place.set(window().scroll_y().unwrap_or_default());
            }
            tell_wrapper();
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
                let _ = window()
                    .location()
                    .set_hash(&hash.as_string().unwrap_or_default());
            }
        });
    });

    // Once the page is there, go to the right place on it.
    use_effect(move || {
        let place = match &*route.read() {
            Some(Route::Front { .. }) => {
                matches!(&*shown.front.read(), Lookup::Found(_)).then_some(None)
            }
            Some(Route::Thread { thread, post }) => {
                let threads = shown.threads.read();
                matches!(threads.get(thread), Some(Lookup::Found(_))).then_some(Some(*post))
            }
            None => None,
        };
        let Some(place) = place.filter(|_| *arrived.peek()) else {
            return;
        };
        arrived.set(false);
        let post = place.flatten().and_then(|post| {
            let document = window().document()?;
            document.get_element_by_id(&hex(&post))
        });
        match (place, post) {
            (_, Some(post)) => post.scroll_into_view(),
            (None, _) => window().scroll_to_with_x_and_y(0.0, *front_place.peek()),
            _ => window().scroll_to_with_x_and_y(0.0, 0.0),
        }
    });
    route
}

fn current() -> Option<Route> {
    Route::parse(&window().location().hash().unwrap_or_default())
}

/// The address bar belongs to Freenet's page wrapper. It needs our address to come back to
/// the same page after a reload.
fn tell_wrapper() {
    let message = js_sys::Object::new();
    let hash = window().location().hash().unwrap_or_default();
    let hash = if hash.is_empty() { "#/".into() } else { hash };
    for (key, value) in [
        ("__freenet_shell__", JsValue::TRUE),
        ("type", "hash".into()),
        ("hash", hash.into()),
    ] {
        let _ = Reflect::set(&message, &key.into(), &value);
    }
    if let Ok(Some(wrapper)) = window().parent() {
        let _ = wrapper.post_message(&message, "*");
    }
}

/// For as long as the page is open.
fn listen(event: &str, act: impl FnMut(web_sys::Event) + 'static) {
    let act = Closure::<dyn FnMut(web_sys::Event)>::new(act);
    let _ = window().add_event_listener_with_callback(event, act.as_ref().unchecked_ref());
    act.forget();
}
