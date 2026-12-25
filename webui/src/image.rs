//! Shows an image only if its bytes have the hash that its post says.

use dioxus::prelude::*;
use freechan_common::v2::MediaCommitments;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// With `grows`, a click shows it in full size, and another one makes it small again.
#[component]
pub fn Image(media: MediaCommitments, #[props(default)] grows: bool) -> Element {
    let mut large = use_signal(|| false);
    let source = use_resource(move || async move { load(media).await.ok() });
    let shown = source.read().clone().flatten();
    let class = match (grows, large()) {
        (false, _) => "thumb",
        (true, false) => "thumb grows",
        (true, true) => "large",
    };
    rsx! {
        if let Some(source) = shown {
            img { class, src: "{source}", alt: "", onclick: move |_| large.set(grows && !large()) }
        }
    }
}

async fn load(media: MediaCommitments) -> Result<String, JsValue> {
    let address = bs58::encode(media.media_key).into_string();
    let path = format!("/v1/contract/web/{address}/image.avif");
    let answer: web_sys::Response = JsFuture::from(crate::window().fetch_with_str(&path))
        .await?
        .dyn_into()?;
    let bytes = js_sys::Uint8Array::new(&JsFuture::from(answer.array_buffer()?).await?);
    if *blake3::hash(&bytes.to_vec()).as_bytes() != media.image_hash {
        return Err("this is not the image of the post".into());
    }
    let kind = web_sys::BlobPropertyBag::new();
    kind.set_type("image/avif");
    let parts = js_sys::Array::of1(&bytes);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &kind)?;
    web_sys::Url::create_object_url_with_blob(&blob)
}
