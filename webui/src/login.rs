//! Logging in with a SkeletonKey. It stays in the memory of this tab, and is never sent.

use crate::{compose::Session, thread::By, window};
use dioxus::{prelude::*, web::WebEventExt};
use freechan_client::{Author, Board, Member};
use wasm_bindgen::JsCast;

#[component]
pub fn Login(board: Board) -> Element {
    let session = use_context::<Session>();
    let mut open = use_signal(|| false);
    let known = session.member.read().clone();
    rsx! {
        div { class: "login",
            if let Some(member) = &known {
                By {
                    author: Author {
                        id: member.id(),
                        nickname: None,
                        since: member.credential.since(),
                    },
                }
                button { onclick: move |_| open.set(true), "Export ID" }
            } else {
                button { onclick: move |_| open.set(true), "Import ID" }
            }
            if known.is_some() {
                button { disabled: session.busy(), onclick: move |_| session.log_out(), "Log out" }
            }
        }
        if open() {
            dialog {
                onmounted: |event| {
                    let dialog: web_sys::HtmlDialogElement = event.data().as_web_event().unchecked_into();
                    // This makes the page behind it wait, and Escape close it.
                    dialog.show_modal().expect("it is on the page and closed");
                },
                oncancel: move |_| open.set(false),
                if let Some(member) = known {
                    Export { text: member.export(), done: move |_| open.set(false) }
                } else {
                    Import {
                        board: board.clone(),
                        done: move |new: Option<Member>| {
                            if let Some(new) = new {
                                session.log_in(new, board.clone());
                            }
                            open.set(false);
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn Import(board: Board, done: EventHandler<Option<Member>>) -> Element {
    let mut text = use_signal(String::new);
    let mut wrong = use_signal(|| None::<String>);
    rsx! {
        h2 { "Import ID" }
        p { "Paste your SkeletonKey here, or choose the file you keep it in. It stays in this tab, and closing the tab logs you out." }
        // Some browsers send text to a server to check its spelling.
        textarea {
            aria_label: "SkeletonKey",
            spellcheck: false,
            autocomplete: "off",
            placeholder: "-----BEGIN OPENSSH PRIVATE KEY-----",
            value: "{text}",
            oninput: move |event| text.set(event.value()),
        }
        input {
            r#type: "file",
            aria_label: "File with your SkeletonKey",
            // The dialog would take this for Escape. It comes when no other file is chosen.
            oncancel: move |event| event.stop_propagation(),
            onchange: move |event| async move {
                if let Some(file) = event.files().first() {
                    wrong.set(None);
                    match file.read_string().await {
                        Ok(read) => text.set(read),
                        Err(_) => wrong.set(Some("This file cannot be read.".into())),
                    }
                }
            },
        }
        if let Some(wrong) = &*wrong.read() {
            p { role: "alert", "{wrong}" }
        }
        p { class: "buttons",
            button { onclick: move |_| done.call(None), "Cancel" }
            button {
                onclick: move |_| match Member::read(&text.read(), &board) {
                    Ok(member) => done.call(Some(member)),
                    Err(why) => wrong.set(Some(why)),
                },
                "Import"
            }
        }
    }
}

#[component]
fn Export(text: String, done: EventHandler<()>) -> Element {
    let mut copied = use_signal(|| false);
    // Not the text itself as the address: browsers keep the addresses of downloads.
    let file = use_hook(|| {
        let parts = js_sys::Array::of1(&text.as_str().into());
        web_sys::Blob::new_with_str_sequence(&parts)
            .and_then(|blob| web_sys::Url::create_object_url_with_blob(&blob))
            .unwrap_or_default()
    });
    use_drop({
        let file = file.clone();
        move || {
            let _ = web_sys::Url::revoke_object_url(&file);
        }
    });
    let copy = move |_| {
        let document = window().document().expect("a page has a document");
        let shown = document.get_element_by_id("skeletonkey");
        if let Some(shown) = shown {
            shown
                .unchecked_ref::<web_sys::HtmlTextAreaElement>()
                .select();
            // Freenet's page wrapper blocks the newer way.
            let document = document.unchecked_ref::<web_sys::HtmlDocument>();
            copied.set(document.exec_command("copy").unwrap_or(false));
        }
    };
    rsx! {
        h2 { "Export ID" }
        p { "This is your SkeletonKey. Whoever has it can write in your name, so show it to nobody. Keep a copy in a safe place: nobody can give you a lost one again." }
        textarea { id: "skeletonkey", aria_label: "SkeletonKey", readonly: true, spellcheck: false, autocomplete: "off", value: "{text}" }
        p { class: "buttons",
            button { onclick: move |_| done.call(()), "Close" }
            a {
                href: "{file}",
                download: "skeletonkey.txt",
                "data-freenet-no-intercept": "true",
                "Save as a file"
            }
            button { onclick: copy, if copied() { "Copied" } else { "Copy" } }
        }
    }
}
