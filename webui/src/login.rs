//! Logging in with a SkeletonKey, which then stays in the member's own node.

use crate::{
    compose::{key_holder, Session},
    thread::By,
    window,
};
use dioxus::{core::spawn_forever, prelude::*, web::WebEventExt};
use freechan_client::{Author, Board, Id, Member, Signer};
use std::future::Future;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Import,
    Export,
    LogOut,
}

#[component]
pub fn Login(board: Board) -> Element {
    let session = use_context::<Session>();
    let mut open = use_signal(|| None);
    let done = move |()| open.set(None);
    rsx! {
        div { class: "login",
            if let Some(pass) = &*session.member.read() {
                By {
                    author: Author {
                        id: pass.member,
                        nickname: None,
                        since: pass.credential.since(),
                    },
                }
                button { onclick: move |_| open.set(Some(Open::Export)), "Export ID" }
                button { disabled: session.busy(), onclick: move |_| open.set(Some(Open::LogOut)), "Log out" }
            } else if *session.known.read() {
                button { onclick: move |_| open.set(Some(Open::Import)), "Import ID" }
            }
        }
        if let Some(what) = open() {
            dialog {
                onmounted: |event| {
                    let dialog: web_sys::HtmlDialogElement = event.data().as_web_event().unchecked_into();
                    // This makes the page behind it wait, and Escape close it.
                    dialog.show_modal().expect("it is on the page and closed");
                },
                oncancel: move |_| open.set(None),
                match what {
                    Open::Import => rsx! { Import { board, done } },
                    Open::Export => rsx! { Export { board, done } },
                    Open::LogOut => rsx! { LogOut { done } },
                }
            }
        }
    }
}

/// The member that a window is about, also when another tab logs in somebody else meanwhile.
fn use_member() -> Result<Id, &'static str> {
    let session = use_context::<Session>();
    use_hook(|| {
        let member = session.member.peek().as_ref().map(|pass| pass.member);
        member.ok_or("You are logged out.")
    })
}

/// Runs to its end also when Escape closes the window, so that the page then shows a login that worked.
fn finish(
    mut waits: Signal<bool>,
    mut wrong: Signal<Option<String>>,
    done: EventHandler<()>,
    task: impl Future<Output = Result<(), String>> + 'static,
) {
    waits.set(true);
    spawn_forever(async move {
        let ended = task.await;
        // The rest is gone with the window.
        if waits.try_write().map(|mut waits| *waits = false).is_err() {
            return;
        }
        match ended {
            Ok(()) => done.call(()),
            Err(why) => wrong.set(Some(why)),
        }
    });
}

#[component]
fn LogOut(done: EventHandler<()>) -> Element {
    let session = use_context::<Session>();
    let waits = use_signal(|| false);
    let wrong = use_signal(|| None::<String>);
    let member = use_member();
    let log_out = move |_| {
        finish(waits, wrong, done, async move {
            key_holder().await?.forget(member?).await?;
            session.forget();
            Ok(())
        })
    };
    rsx! {
        h2 { "Log out" }
        p { "This removes your SkeletonKey from your Freenet node, and logs out all your tabs. Do you have a copy of it? Without one, you can never write as this member again. \"Export ID\" gives you one. What you wrote here and did not send is lost too." }
        if let Some(wrong) = &*wrong.read() {
            p { role: "alert", "{wrong}" }
        }
        p { class: "buttons",
            button { disabled: waits(), onclick: move |_| done.call(()), "Cancel" }
            button { disabled: waits(), onclick: log_out, "I have a copy, log out" }
        }
    }
}

#[component]
fn Import(board: Board, done: EventHandler<()>) -> Element {
    let session = use_context::<Session>();
    let waits = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut wrong = use_signal(|| None::<String>);
    let import = move |_| {
        let (board, text) = (board.clone(), text.peek().clone());
        finish(waits, wrong, done, async move {
            let member = Member::read(&text, &board)?;
            key_holder().await?.keep(&member).await?;
            session.log_in(member.pass(), board);
            Ok(())
        })
    };
    rsx! {
        h2 { "Import ID" }
        p { "Paste your SkeletonKey here, or choose the file you keep it in. It stays in your Freenet node until you log out. Everyone who uses this computer can write as you until then." }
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
            button { disabled: waits(), onclick: move |_| done.call(()), "Cancel" }
            button { disabled: waits(), onclick: import, "Import" }
        }
    }
}

/// Freenet asks the member before it gives the key.
#[component]
fn Export(board: Board, done: EventHandler<()>) -> Element {
    let member = use_member();
    let key = use_resource(move || {
        let board = board.clone();
        async move { Ok::<_, String>(key_holder().await?.export(member?, &board).await?.export()) }
    });
    rsx! {
        h2 { "Export ID" }
        match &*key.read() {
            Some(Ok(text)) => rsx! { Key { text: text.clone(), done } },
            other => rsx! {
                if let Some(Err(why)) = other {
                    p { role: "alert", "{why}" }
                } else {
                    p { role: "status", "Freenet asks you first whether freechan may read your key. The question is above this page, for a minute." }
                }
                p { class: "buttons",
                    button { onclick: move |_| done.call(()), "Close" }
                }
            },
        }
    }
}

#[component]
fn Key(text: String, done: EventHandler<()>) -> Element {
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
