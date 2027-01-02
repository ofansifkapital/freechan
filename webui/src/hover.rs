//! A box over the page with what the mouse is on: a file in full size, or a post.

use crate::reader::{Lookup, Shown, Want};
use crate::{attachment::Whole, thread::Post, window, Go, Note};
use dioxus::{core::Task, prelude::*};
use freechan_client::Route;
use freechan_common::v2::{File, PostRef};
use gloo_timers::future::TimeoutFuture;

#[derive(Clone, PartialEq)]
pub enum Under {
    /// With the address of its preview.
    File(File, String),
    Post(PostRef),
}

/// What the mouse is on, and where it came in.
#[derive(Clone, Copy, PartialEq)]
pub struct Hover(Signal<Option<(Under, f64, f64)>>);

impl Hover {
    pub fn new() -> Self {
        Self(use_context_provider(|| Self(Signal::new(None))).0)
    }

    pub fn close(mut self) {
        self.0.set(None);
    }
}

/// With `rest`, the mouse must stand still for so many milliseconds first.
#[component]
pub fn Hoverable(under: Under, #[props(default)] rest: u32, children: Element) -> Element {
    let mut hover = use_context::<Hover>();
    let reader = use_coroutine_handle::<Want>();
    let mut waits = use_hook(|| CopyValue::new(None::<Task>));
    let mut leave = move || {
        if let Some(task) = waits.take() {
            task.cancel();
        }
        hover.close();
    };
    use_drop({
        // The mouse does not leave what is taken from the page under it.
        let under = under.clone();
        move || {
            let mine = |(there, ..): &(Under, _, _)| *there == under;
            if hover.0.peek().as_ref().is_some_and(mine) {
                hover.close();
            }
        }
    });
    rsx! {
        span {
            // Not on entering: a new page can put a link under a mouse that rests.
            onpointermove: move |event| {
                // A finger only taps.
                if event.pointer_type() != "mouse" || hover.0.peek().is_some() {
                    return;
                }
                let (under, at) = (under.clone(), event.client_coordinates());
                let show = move || {
                    if let Under::Post(post) = under {
                        reader.send(Want::Post(post));
                    }
                    hover.0.set(Some((under, at.x, at.y)));
                };
                let task = spawn(async move {
                    TimeoutFuture::new(rest).await;
                    show();
                });
                if let Some(before) = waits.replace(Some(task)) {
                    before.cancel();
                }
            },
            onpointerleave: move |_| leave(),
            onclick: move |_| leave(),
            {children}
        }
    }
}

/// A link to a post, which shows the post under the mouse.
#[component]
pub fn PostLink(to: PostRef, text: String) -> Element {
    rsx! {
        Hoverable { under: Under::Post(to), Go { to: Route::to_post(&to), "{text}" } }
    }
}

/// It opens towards the side of the window that has more room.
#[component]
pub fn HoverBox(shown: Shown) -> Element {
    let hover = use_context::<Hover>();
    let Some((under, x, y)) = hover.0.read().clone() else {
        return rsx! {};
    };
    let size = |side: Result<_, _>| {
        side.ok()
            .and_then(|s: js_sys::wasm_bindgen::JsValue| s.as_f64())
    };
    let width = size(window().inner_width()).unwrap_or_default();
    let height = size(window().inner_height()).unwrap_or_default();
    let place = |at: f64, whole: f64, start: &str, end: &str| {
        if at < whole / 2.0 {
            (format!("{start}: {}px;", at + 12.0), whole - at - 24.0)
        } else {
            (format!("{end}: {}px;", whole - at + 12.0), at - 24.0)
        }
    };
    let (across, room) = place(x, width, "left", "right");
    let (down, _) = place(y, height, "top", "bottom");
    match under {
        Under::File(file, preview) => rsx! {
            Whole { class: "hover", style: "{across} max-width: {room}px", file, preview }
        },
        Under::Post(at) => {
            let threads = shown.threads.read();
            let found = match threads.get(&at.thread_id) {
                Some(Lookup::Found(page)) => {
                    page.find(&at.post_id[..]).cloned().ok_or("Post not found.")
                }
                Some(Lookup::Missing) => Err("Post not found."),
                _ => Err("Loading ..."),
            };
            rsx! {
                div { class: "hover", style: "{across} {down} max-width: {room}px",
                    match found {
                        Ok(post) => rsx! { Post { post, preview: true } },
                        Err(why) => rsx! { Note { text: why } },
                    }
                }
            }
        }
    }
}
