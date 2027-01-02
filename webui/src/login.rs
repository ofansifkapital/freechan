//! Logging in with a SkeletonKey, which then stays in the member's own node.

use crate::{
    compose::{key_holder, Session},
    now,
    thread::By,
    window, Web,
};
use dioxus::{core::spawn_forever, prelude::*, web::WebEventExt};
use freechan_client::{name, new_key, public, secret_text, Author, Board, Id, Member, Signer};
use std::future::Future;
use wasm_bindgen::JsCast;

#[derive(Clone, Copy, PartialEq)]
enum Open {
    New,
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
                button { disabled: session.busy(), onclick: move |_| open.set(Some(Open::LogOut)), "Logout" }
            } else if *session.known.read() {
                button { onclick: move |_| open.set(Some(Open::New)), "New ID" }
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
                    Open::New => rsx! { New { board, done } },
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
        p { "This removes your SkeletonKey from your Freenet node, and logs out all your tabs. Do you have a copy of it, with the certificate below the secret key? Without one, you can never write as this member again. \"Export ID\" gives you one. What you wrote here and did not send is lost too." }
        if let Some(wrong) = &*wrong.read() {
            p { role: "alert", "{wrong}" }
        }
        p { class: "buttons",
            button { disabled: waits(), onclick: move |_| done.call(()), "Cancel" }
            button { disabled: waits(), onclick: log_out, "I have a copy, log out" }
        }
    }
}

const TOGETHER: &str = "Add it below your secret key, in the same file. Together they are your SkeletonKey. Then click \"Import ID\".";

/// On the reader's own node. The public link would lead to a page on the web that asks where to open it.
#[component]
fn Room(link: String) -> Element {
    let here = link.replacen("https://freenet.org/open#", "/v1/contract/web/", 1);
    rsx! {
        Web { address: here, "the room" }
    }
}

/// Makes a key. freechan does not keep it: the member brings it back with the certificate.
#[component]
fn New(board: Board, done: EventHandler<()>) -> Element {
    let mut key = use_signal(new_key);
    let mut taken = use_signal(|| false);
    // The member took a copy, and then said that it is safe.
    let mut copied = use_signal(|| false);
    let mut saved = use_signal(|| false);
    let id = public(&key.read());
    let own = name(&id);
    rsx! {
        h2 { "New ID" }
        if !taken() {
            p { "Your browser has made a key. This is your ID on this board:" }
            p { By { author: Author { id, nickname: None, since: now() } } }
            p { "It is not your username. You can choose a name freely in each post, such as \"claudia\", and change it at any time. The ID always stands next to it and stays the same, so nobody can pass for you. You can make another one until you like it." }
            p { class: "buttons",
                button { onclick: move |_| done.call(()), "Cancel" }
                button { onclick: move |_| key.set(new_key()), "Another ID" }
                button { onclick: move |_| taken.set(true), "Take this ID" }
            }
        } else if !saved() {
            p { "This is the secret key of {own}. Whoever has it can write in your name, so show it to nobody. Save it now, in a safe place: this page does not keep it, and nobody can give you a lost one again. If you copy it, paste it there before you go on. If you save it as a file, look whether the file is there." }
            Text {
                label: "Secret key",
                text: secret_text(&key.read()),
                file: "{own}.txt",
                done,
                taken: move |()| copied.set(true),
            }
            p { class: "buttons",
                button { disabled: !copied(), onclick: move |_| saved.set(true), "I have saved it" }
            }
        } else {
            if let Some(room) = &board.room {
                p { "Now you need a certificate. You get it in our chat room on River, from a bot called skellybot." }
                p {
                    "1. Open "
                    Room { link: room }
                    ", and send the line below there. It is not secret, but everyone there can see that it belongs to your name on this board, {own}."
                }
                p { "2. If River asks for a display name, best keep the random one that it suggests." }
                p { "3. The bot answers with a certificate. {TOGETHER}" }
                Text { label: "Line to send", text: board.request(&id), done }
            } else {
                p { "Now you need a certificate. Send this line to the admin of this board. It is not secret, but whoever sees it knows your name here." }
                Text { label: "Line to send", text: board.request(&id), done }
                p { "You get a certificate back. {TOGETHER}" }
            }
        }
    }
}

const OUTLINE: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
...
-----END OPENSSH PRIVATE KEY-----
-----BEGIN SKELETONKEY CERTIFICATE-----
ssh-ed25519-cert-v01@openssh.com AAAA...
-----END SKELETONKEY CERTIFICATE-----";

#[component]
fn Import(board: Board, done: EventHandler<()>) -> Element {
    let session = use_context::<Session>();
    let waits = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut wrong = use_signal(|| None::<String>);
    let room = board.room.clone().unwrap_or_default();
    let import = move |_| {
        let (board, text) = (board.clone(), text());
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
            placeholder: OUTLINE,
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
            p { role: "alert",
                match wrong.split_once(&room) {
                    Some((before, after)) if !room.is_empty() => rsx! {
                        "{before}"
                        Room { link: room }
                        "{after}"
                    },
                    _ => rsx! { "{wrong}" },
                }
            }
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
            Some(Ok(text)) => rsx! {
                p { "This is your SkeletonKey. Whoever has it can write in your name, so show it to nobody. Keep a copy in a safe place: nobody can give you a lost one again." }
                Text { label: "SkeletonKey", text: text.clone(), file: "skeletonkey.txt", done }
            },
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

/// A text to take along: to copy, and with the name of a `file` also to save. `taken` hears of it.
#[component]
fn Text(
    label: String,
    text: String,
    file: Option<String>,
    done: EventHandler<()>,
    #[props(default)] taken: EventHandler<()>,
) -> Element {
    let mut copied = use_signal(|| "Copy");
    // Not the text itself as the address: browsers keep the addresses of downloads.
    let address = use_hook(|| {
        let parts = js_sys::Array::of1(&text.as_str().into());
        web_sys::Blob::new_with_str_sequence(&parts)
            .and_then(|blob| web_sys::Url::create_object_url_with_blob(&blob))
            .unwrap_or_default()
    });
    use_drop({
        let address = address.clone();
        move || {
            let _ = web_sys::Url::revoke_object_url(&address);
        }
    });
    let mut shown = use_signal(|| None::<web_sys::HtmlTextAreaElement>);
    let copy = move |_| {
        let document = window().document().expect("a page has a document");
        if let Some(shown) = &*shown.peek() {
            shown.select();
            // Freenet's page wrapper blocks the newer way.
            let document = document.unchecked_ref::<web_sys::HtmlDocument>();
            let done = document.exec_command("copy").unwrap_or(false);
            copied.set(if done { "Copied" } else { "Copy it by hand" });
        }
    };
    // Part of a key is no copy of it.
    let all = move || {
        shown.peek().as_ref().is_some_and(|shown| {
            let (start, end) = (shown.selection_start(), shown.selection_end());
            let text = shown.value().trim_end().len() as u32;
            start == Ok(Some(0)) && end.is_ok_and(|end| end >= Some(text))
        })
    };
    rsx! {
        textarea {
            class: if file.is_none() { "short" },
            aria_label: label,
            readonly: true,
            spellcheck: false,
            autocomplete: "off",
            value: "{text}",
            oncopy: move |_| if all() { taken.call(()) },
            onmounted: move |event| shown.set(Some(event.data().as_web_event().unchecked_into())),
        }
        p { class: "buttons",
            button { onclick: move |_| done.call(()), "Close" }
            if let Some(file) = &file {
                a {
                    href: "{address}",
                    download: "{file}",
                    "data-freenet-no-intercept": "true",
                    onclick: move |_| taken.call(()),
                    "Save as a file"
                }
            }
            button { onclick: copy, "{copied}" }
        }
    }
}
