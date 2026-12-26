//! Makes the small picture that stands for a file.

use crate::{attachment::source, window};
use freechan_client::{is_preview, Kind};
use js_sys::{Function, Promise, Uint8Array};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{HtmlCanvasElement, HtmlImageElement, HtmlVideoElement};

/// Twice what a page shows, for screens with small dots.
const SIZE: (f64, f64) = (400.0, 300.0);

/// `None` if the browser can show the file, but cannot make a WebP picture.
pub async fn preview(file: &[u8], kind: Kind) -> Result<Option<Vec<u8>>, String> {
    let unreadable = |_| "Your browser cannot show this file. It may be damaged.";
    let address = source(file, kind.mime()).map_err(unreadable)?;
    let drawn = match kind {
        Kind::Image => draw_image(&address).await,
        Kind::Video => draw_video(&address).await,
    };
    let _ = web_sys::Url::revoke_object_url(&address);
    let made = small_webp(&drawn.map_err(unreadable)?).await.ok();
    Ok(made.filter(|made| is_preview(made)))
}

async fn draw_image(address: &str) -> Result<HtmlCanvasElement, JsValue> {
    let image = HtmlImageElement::new()?;
    image.set_src(address);
    JsFuture::from(image.decode()).await?;
    let size = (image.natural_width(), image.natural_height());
    let (canvas, brush, width, height) = canvas(size)?;
    brush.draw_image_with_html_image_element_and_dw_and_dh(&image, 0.0, 0.0, width, height)?;
    Ok(canvas)
}

/// The picture at one second, or in the middle of a shorter video.
async fn draw_video(address: &str) -> Result<HtmlCanvasElement, JsValue> {
    let video: HtmlVideoElement = create("video")?;
    video.set_muted(true);
    video.set_preload("auto");
    let mut start = |done: Function, failed: Function| {
        video.set_onloadeddata(Some(&done));
        video.set_onerror(Some(&failed));
        video.set_src(address);
    };
    JsFuture::from(Promise::new(&mut start)).await?;
    let mut seek = |done: Function, failed: Function| {
        video.set_onseeked(Some(&done));
        video.set_onerror(Some(&failed));
        video.set_current_time((video.duration() / 2.0).min(1.0));
    };
    JsFuture::from(Promise::new(&mut seek)).await?;
    let size = (video.video_width(), video.video_height());
    let (canvas, brush, width, height) = canvas(size)?;
    brush.draw_image_with_html_video_element_and_dw_and_dh(&video, 0.0, 0.0, width, height)?;
    Ok(canvas)
}

fn create<T: JsCast>(name: &str) -> Result<T, JsValue> {
    let document = window().document().ok_or("no document")?;
    Ok(document.create_element(name)?.unchecked_into())
}

type Canvas = (
    HtmlCanvasElement,
    web_sys::CanvasRenderingContext2d,
    f64,
    f64,
);

/// Something to draw on, in the shape of the file.
fn canvas((width, height): (u32, u32)) -> Result<Canvas, JsValue> {
    if width == 0 || height == 0 {
        return Err("there is no picture".into());
    }
    let (width, height) = (width as f64, height as f64);
    let scale = (SIZE.0 / width).min(SIZE.1 / height).min(1.0);
    let (width, height) = ((width * scale).max(1.0), (height * scale).max(1.0));
    let canvas: HtmlCanvasElement = create("canvas")?;
    canvas.set_width(width as u32);
    canvas.set_height(height as u32);
    let brush = canvas.get_context("2d")?.ok_or("no canvas")?;
    Ok((canvas, brush.unchecked_into(), width, height))
}

/// Browsers that cannot make WebP answer with another kind.
async fn small_webp(canvas: &HtmlCanvasElement) -> Result<Vec<u8>, JsValue> {
    let mut make = |done: Function, failed: Function| {
        let made = Closure::once_into_js(move |blob: JsValue| {
            let _ = done.call1(&JsValue::NULL, &blob);
        });
        let quality = JsValue::from(0.8);
        let made = made.unchecked_ref();
        let started = canvas.to_blob_with_type_and_encoder_options(made, "image/webp", &quality);
        if let Err(why) = started {
            let _ = failed.call1(&JsValue::NULL, &why);
        }
    };
    let blob: web_sys::Blob = JsFuture::from(Promise::new(&mut make)).await?.dyn_into()?;
    let bytes = JsFuture::from(blob.array_buffer()).await?;
    Ok(Uint8Array::new(&bytes).to_vec())
}
