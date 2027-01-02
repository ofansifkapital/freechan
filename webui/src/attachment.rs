//! Shows the file of a post: a small preview, and the file itself only when someone looks at
//! it. What does not keep to the rules of a board gets a link instead.

use crate::hover::{Hover, Hoverable, Under};
use crate::{window, Go, Note};
use dioxus::{prelude::*, web::WebEventExt};
use freechan_client::{is_preview, kind, link, path, Id, Kind, Route, MAX_FILE, MAX_PREVIEW};
use freechan_common::v2::{Attachment, File};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// The files that turned out not to be what their posts say.
#[derive(Clone, Copy)]
pub struct Wrong(pub Signal<HashSet<File>>);

/// With `to`, a click leads there. Without it, a click shows the file in full size, and another one
/// makes it small again. On a video, that one belongs to its controls.
#[component]
pub fn Attached(attachment: Attachment, #[props(default)] to: Option<Route>) -> Element {
    let wrong = use_context::<Wrong>().0;
    let mut large = use_signal(|| false);
    let Attachment { file, preview } = attachment;
    let source = use_resource(use_reactive(&preview, |preview| async move {
        load_preview(&preview?).await.ok()
    }));
    let Some(source) = source.read().clone() else {
        return rsx! {};
    };
    let source = source.filter(|_| !wrong.read().contains(&file));
    let Some(source) = source else {
        return rsx! { FileLink { class: "thumb file", file } };
    };
    if large() {
        return rsx! {
            Whole { file, preview: source, contract: move |()| large.set(false) }
        };
    }
    let image = rsx! {
        Hoverable { under: Under::File(file.clone(), source.clone()),
            img { class: "thumb", src: "{source}", alt: "Preview of {file.name}" }
        }
    };
    match to {
        Some(to) => rsx! { Go { to, {image} } },
        None => rsx! {
            button { class: "grows", onclick: move |_| large.set(true), {image} }
        },
    }
}

/// Opens the file in a new tab, straight from the node.
#[component]
pub fn FileLink(file: File, #[props(default)] class: String) -> Element {
    let link = link(&file);
    let short = format!("{}\u{2026}/{}", &link[..link.len().min(15)], file.name);
    rsx! {
        a {
            class,
            href: path(&file.address, &file.name),
            title: "{link}",
            target: "_blank",
            rel: "noopener noreferrer",
            "{short}"
        }
    }
}

/// The file itself, with the preview in its place until it is there. With `contract`, it stands in
/// the page, and the reader can make it small again.
#[component]
pub fn Whole(
    file: File,
    preview: String,
    #[props(default)] class: String,
    #[props(default)] style: String,
    contract: Option<EventHandler<()>>,
) -> Element {
    let mut wrong = use_context::<Wrong>().0;
    let hover = use_context::<Hover>();
    let loaded = use_resource(use_reactive(&file, move |file| async move {
        let loaded = load(&file).await;
        if let Err(Failure::Wrong) = loaded {
            hover.close();
            wrong.write().insert(file);
        }
        loaded.ok()
    }));
    let loaded = loaded.read().clone();
    let video = matches!(loaded, Some(Some((_, Kind::Video))));
    let controls = contract.is_some();
    let shown = match loaded {
        Some(Some((source, Kind::Video))) => rsx! {
            video { class, style, src: "{source}", controls, r#loop: true, onmounted: play }
        },
        Some(Some((source, Kind::Image))) => rsx! {
            img { class, style, src: "{source}", alt: "" }
        },
        Some(None) => rsx! {
            div { class, style, Note { text: "Freenet cannot find this file." } }
        },
        None => rsx! {
            img { class: "{class} loading", style, src: "{preview}", alt: "Loading ..." }
        },
    };
    match contract {
        None => shown,
        Some(contract) if video => rsx! {
            div { class: "large",
                button { onclick: move |_| contract.call(()), "contract" }
                {shown}
            }
        },
        Some(contract) => rsx! {
            button { class: "large", title: "Make it small again", onclick: move |_| contract.call(()),
                {shown}
            }
        },
    }
}

/// Browsers refuse sound until the reader has clicked somewhere on the page.
fn play(event: MountedEvent) {
    let video: web_sys::HtmlVideoElement = event.data().as_web_event().unchecked_into();
    spawn(async move {
        let Ok(playing) = video.play() else { return };
        if JsFuture::from(playing).await.is_err() {
            video.set_muted(true);
            if let Ok(playing) = video.play() {
                let _ = JsFuture::from(playing).await;
            }
        }
    });
}

enum Failure {
    Missing,
    /// It is there, but it is not what the post says, or not allowed.
    Wrong,
}

thread_local! {
    /// The files that were loaded and checked, by their hash, with their addresses in this tab.
    static FILES: RefCell<HashMap<Id, (String, Kind)>> = RefCell::default();
    static PREVIEWS: RefCell<HashMap<Id, String>> = RefCell::default();
}

async fn load(file: &File) -> Result<(String, Kind), Failure> {
    if let Some(known) = FILES.with_borrow(|files| files.get(&file.hash).cloned()) {
        return Ok(known);
    }
    let bytes = fetch_checked(file, MAX_FILE).await?;
    let kind = kind(&bytes).map_err(|_| Failure::Wrong)?;
    let source = source(&bytes, kind.mime()).map_err(|_| Failure::Wrong)?;
    FILES.with_borrow_mut(|files| files.insert(file.hash, (source.clone(), kind)));
    Ok((source, kind))
}

async fn load_preview(file: &File) -> Result<String, Failure> {
    if let Some(known) = PREVIEWS.with_borrow(|files| files.get(&file.hash).cloned()) {
        return Ok(known);
    }
    let bytes = fetch_checked(file, MAX_PREVIEW).await?;
    if !is_preview(&bytes) {
        return Err(Failure::Wrong);
    }
    let source = source(&bytes, "image/webp").map_err(|_| Failure::Wrong)?;
    PREVIEWS.with_borrow_mut(|files| files.insert(file.hash, source.clone()));
    Ok(source)
}

async fn fetch_checked(file: &File, limit: usize) -> Result<Vec<u8>, Failure> {
    let bytes = fetch_up_to(&path(&file.address, &file.name), limit).await;
    let bytes = bytes.ok().flatten().ok_or(Failure::Missing)?;
    match *blake3::hash(&bytes).as_bytes() == *file.hash {
        true => Ok(bytes),
        false => Err(Failure::Wrong),
    }
}

/// Reads something from the node.
pub async fn fetch(path: &str) -> Result<Vec<u8>, String> {
    let bytes = fetch_up_to(path, usize::MAX).await?;
    bytes.ok_or("it is too large".into())
}

/// Reads something from the node. `None` if it has more bytes than `limit`.
pub async fn fetch_up_to(path: &str, limit: usize) -> Result<Option<Vec<u8>>, String> {
    let read = async {
        let answer = JsFuture::from(window().fetch_with_str(path)).await?;
        let answer: web_sys::Response = answer.dyn_into()?;
        if !answer.ok() {
            return Err(JsValue::from(answer.status()));
        }
        let size = answer.headers().get("content-length")?;
        let size = size.and_then(|size| size.parse().ok());
        if size.is_some_and(|size: usize| size > limit) {
            if let Some(rest) = answer.body() {
                JsFuture::from(rest.cancel()).await?;
            }
            return Ok(None);
        }
        JsFuture::from(answer.array_buffer()?).await.map(Some)
    };
    let bytes = read
        .await
        .map_err(|e| format!("cannot read {path}: {e:?}"))?;
    Ok(bytes.map(|bytes| js_sys::Uint8Array::new(&bytes).to_vec()))
}

/// An address inside this tab, for an element to show these bytes.
pub fn source(bytes: &[u8], mime: &str) -> Result<String, JsValue> {
    let kind = web_sys::BlobPropertyBag::new();
    kind.set_type(mime);
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &kind)?;
    web_sys::Url::create_object_url_with_blob(&blob)
}
