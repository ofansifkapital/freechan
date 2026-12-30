//! The form for a reply or a new thread. What a member wrote stays until it is sent, also when
//! they look at another page.

use crate::attachment::{fetch, source, FileLink};
use crate::reader::{Lookup, Shown};
use crate::{
    code, place::listen, preview::preview, server, version::own_box, vote::Votes, window, Note,
};
use dioxus::{core::spawn_forever, prelude::*};
use freechan_client::*;
use freechan_common::v2::{Attachment, File, PostRef, PostV2, MAX_NICKNAME, MAX_TITLE_V2};
use futures::future::try_join;
use gloo_timers::future::TimeoutFuture;
use std::{cell::Cell, collections::HashMap, future::Future, rc::Rc};
use wasm_bindgen::JsCast;

/// Keeps the member's key, in their own node.
pub async fn key_holder() -> Result<KeyHolder, String> {
    let page = own_box().ok_or("This page does not come from a Freenet node.")?;
    Ok(KeyHolder::new(
        server(),
        code("skeletonkey-delegate").await?,
        &page,
    ))
}

/// The member that is logged in, and what they are writing.
#[derive(Clone, Copy)]
pub struct Session {
    pub member: Signal<Option<Pass>>,
    /// Whether we know yet if somebody is logged in.
    pub known: Signal<bool>,
    nickname: Signal<String>,
    /// By thread. A new thread has none yet.
    writings: Signal<HashMap<Option<Id>, Writing>>,
    /// Who wrote them.
    writer: Signal<Option<Id>>,
    votes: Votes,
}

#[derive(Clone, Default, PartialEq)]
struct Writing {
    draft: Draft,
    file: Option<Picked>,
    /// A link to a file, which is not added yet.
    pasted: String,
    /// It may be in its thread already, so to try again, the same post must go out.
    signed: Option<PostV2>,
    /// What is going on, while nothing can be changed.
    busy: Option<&'static str>,
    wrong: Option<String>,
}

#[derive(Clone, PartialEq)]
struct Picked {
    file: Source,
    /// The preview, and its address inside this tab.
    preview: Option<(Rc<Vec<u8>>, String)>,
    /// Why there is no preview.
    why: Option<String>,
}

#[derive(Clone, PartialEq)]
enum Source {
    New(Rc<Vec<u8>>, &'static str),
    /// Freenet has it already.
    Old(File),
}

impl Session {
    pub fn provide() {
        let session = Self {
            member: use_signal(|| None),
            known: use_signal(|| false),
            nickname: use_signal(String::new),
            writings: use_signal(HashMap::new),
            writer: use_signal(|| None),
            votes: use_context(),
        };
        use_context_provider(|| session);
        let board = use_context::<Board>();
        use_hook(|| {
            let looking = Rc::new(Cell::new(false));
            let look = move || {
                if looking.replace(true) {
                    return;
                }
                let (board, looking) = (board.clone(), looking.clone());
                spawn_forever(async move {
                    session.look(board).await;
                    looking.set(false);
                });
            };
            look();
            listen("visibilitychange", {
                let look = look.clone();
                move |_| look()
            });
            listen("focus", move |_| look());
        });
    }

    /// Follows the delegate: another tab may have logged in or out.
    async fn look(mut self, board: Board) {
        let before = self.member.peek().clone();
        let there = loop {
            match async { key_holder().await?.who(&board).await }.await {
                Ok(there) => break there,
                // Without an answer, all stays as it is.
                Err(_) if *self.known.peek() => return,
                Err(_) => TimeoutFuture::new(3000).await,
            }
        };
        if there != before && before == *self.member.peek() && !self.busy() {
            self.leave();
            if let Some(there) = there {
                self.log_in(there, board);
            }
        }
        if !*self.known.peek() {
            self.known.set(true);
        }
    }

    pub async fn signer(self) -> Result<LoggedIn, String> {
        let pass = self.member.peek().clone();
        Ok(LoggedIn {
            pass: pass.ok_or("You are logged out.")?,
            holder: key_holder().await?,
        })
    }

    /// Also looks up the name that the member used last.
    pub fn log_in(mut self, member: Pass, board: Board) {
        let id = member.member;
        if self.writer.replace(Some(id)) != Some(id) {
            self.nickname.set(String::new());
            self.writings.write().clear();
        }
        self.member.set(Some(member));
        spawn_forever(async move {
            // The node throws them away when a newer webUI arrives, and this page may need them then.
            let boxes = [List::PROGRAM, ThreadBox::PROGRAM];
            for program in boxes.into_iter().chain([ReputationBox::PROGRAM]) {
                let _ = code(program).await;
            }
        });
        spawn_forever(async move {
            let last =
                async { nickname(&mut Node::connect(&server()).await?, &board, code, id).await };
            let same = |member: &Option<Pass>| member.as_ref().is_some_and(|m| m.member == id);
            if let Ok(Some(last)) = last.await {
                if same(&self.member.peek()) && self.nickname.peek().is_empty() {
                    self.nickname.set(last);
                }
            }
        });
    }

    /// Nobody is logged in any more. What the member wrote stays, for when they come back.
    fn leave(mut self) {
        self.member.set(None);
        self.votes.forget();
    }

    /// As `leave`, and clears what the member wrote.
    pub fn forget(mut self) {
        self.leave();
        self.writer.set(None);
        self.nickname.set(String::new());
        self.writings.write().clear();
    }

    /// Whether something is not sent yet. Another tab may have logged out since.
    pub fn is_writing(self) -> bool {
        let unsent = |w: &Writing| {
            // Neither is lost: why the last try failed, and the name, which has a field of its own.
            let mut w = w.clone();
            (w.wrong, w.draft.nickname) = Default::default();
            w != Writing::default()
        };
        self.writings.read().values().any(unsent)
    }

    /// Whether something is on its way.
    pub fn busy(self) -> bool {
        self.votes.busy() || self.writings.read().values().any(|w| w.busy.is_some())
    }

    /// Adds a quote of this post to the reply.
    pub fn quote(self, post: &PostRef) {
        self.change(Some(post.thread_id), |writing| {
            if writing.signed.is_some() || writing.busy.is_some() {
                return;
            }
            let text = &mut writing.draft.text;
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            // Longer than what a page shows: with 8 characters, someone could make another post
            // that starts the same.
            *text += &format!(">>{}\n", hex(&post.post_id[..8]));
        });
        let form = window()
            .document()
            .and_then(|d| d.get_element_by_id("write"));
        if let Some(form) = form {
            form.scroll_into_view();
            let _ = form.unchecked_ref::<web_sys::HtmlElement>().focus();
        }
    }

    fn change(mut self, thread: Option<Id>, change: impl FnOnce(&mut Writing)) {
        change(self.writings.write().entry(thread).or_default());
    }
}

/// Without `thread`, it starts a new one.
#[component]
pub fn Compose(board: Board, #[props(default)] thread: Option<Id>) -> Element {
    let shown = use_context::<Shown>();
    let session = use_context::<Session>();
    let mut nickname = session.nickname;
    let writing = session.writings.read().get(&thread).cloned();
    let Writing {
        draft,
        file,
        pasted,
        busy,
        wrong,
        signed,
    } = writing.unwrap_or_default();
    if session.member.read().is_none() {
        return rsx! { Note { text: "Import your ID to write, or make a new one." } };
    }
    let waits = busy.is_some() || signed.is_some();
    let link = pasted.clone();
    let check = move |_| {
        let link = link.clone();
        session.change(thread, |w| w.pasted.clear());
        pick(session, thread, async move { linked(&link).await });
    };
    rsx! {
        section { class: "compose", "aria-label": if thread.is_some() { "Reply" } else { "New thread" },
            input {
                aria_label: "Name",
                placeholder: "name (optional): a to z and _",
                autocomplete: "off",
                maxlength: MAX_NICKNAME as i64,
                disabled: waits,
                value: "{nickname}",
                oninput: move |event| nickname.set(event.value()),
            }
            if thread.is_none() {
                input {
                    aria_label: "Title",
                    placeholder: "title",
                    autocomplete: "off",
                    maxlength: MAX_TITLE_V2 as i64,
                    disabled: waits,
                    value: "{draft.title}",
                    oninput: move |event| session.change(thread, |w| w.draft.title = event.value()),
                }
                p { role: "group", "aria-label": "Tags",
                    for (tag, _) in shown.tags() {
                        label {
                            input {
                                r#type: "checkbox",
                                disabled: waits,
                                checked: draft.tags.contains(&tag),
                                onchange: {
                                    let tag = tag.clone();
                                    move |event: Event<FormData>| session.change(thread, |w| {
                                        w.draft.tags.retain(|t| *t != tag);
                                        if event.checked() {
                                            w.draft.tags.push(tag.clone());
                                        }
                                    })
                                },
                            }
                            " {tag}"
                        }
                    }
                }
            }
            textarea {
                id: "write",
                aria_label: "Text",
                disabled: waits,
                value: "{draft.text}",
                oninput: move |event| session.change(thread, |w| w.draft.text = event.value()),
            }
            if let Some(file) = file {
                p { class: "picked",
                    if let Some((_, preview)) = &file.preview {
                        img { src: "{preview}", alt: "Preview" }
                    }
                    if let Source::Old(file) = file.file {
                        FileLink { file }
                    }
                    if let Some(why) = file.why {
                        "Shown as a link only. {why}"
                    }
                    button {
                        disabled: waits,
                        onclick: move |_| session.change(thread, |w| w.file = None),
                        "Remove the file"
                    }
                }
            } else {
                p { class: "file",
                    input {
                        r#type: "file",
                        aria_label: "File",
                        title: "An AVIF image, or a WebM video with AV1 and Opus. At most 4 MB.",
                        accept: ".avif,.webm",
                        disabled: waits,
                        onchange: move |event| {
                            if let Some(file) = event.files().first().cloned() {
                                pick(session, thread, async move {
                                    fits(file.size() as usize)?;
                                    let read = file.read_bytes().await;
                                    picked(read.map_err(|_| "This file cannot be read.")?.to_vec()).await
                                });
                            }
                        },
                    }
                    input {
                        aria_label: "Link to a file",
                        placeholder: "or a link: freenet:...",
                        autocomplete: "off",
                        disabled: waits,
                        value: "{pasted}",
                        oninput: move |event| session.change(thread, |w| w.pasted = event.value()),
                    }
                    button { disabled: waits || pasted.is_empty(), onclick: check, "Add" }
                }
            }
            if let Some(wrong) = wrong {
                p { role: "alert", "{wrong}" }
            }
            p { class: "buttons",
                if let Some(busy) = busy {
                    span { role: "status", "{busy}" }
                }
                if signed.is_some() && busy.is_none() {
                    button {
                        title: "If the post has arrived already, this makes a second one.",
                        onclick: move |_| session.change(thread, |w| (w.signed, w.wrong) = (None, None)),
                        "Change it"
                    }
                }
                button {
                    disabled: busy.is_some(),
                    onclick: move |_| submit(session, shown, board.clone(), thread),
                    if signed.is_some() { "Try again" } else { "Send" }
                }
            }
        }
    }
}

/// Not bound to the form, which goes away when the member looks at another page.
fn pick(
    session: Session,
    thread: Option<Id>,
    find: impl Future<Output = Result<Picked, String>> + 'static,
) {
    session.change(thread, |w| {
        (w.busy, w.wrong) = (Some("Checking the file ..."), None);
    });
    spawn_forever(async move {
        let found = find.await;
        session.change(thread, |w| {
            w.busy = None;
            match found {
                Ok(file) => w.file = Some(file),
                Err(why) => w.wrong = Some(why),
            }
        });
    });
}

async fn picked(bytes: Vec<u8>) -> Result<Picked, String> {
    let kind = kind(&bytes)?;
    let preview = with_address(preview(&bytes, kind).await?)?;
    let why = preview
        .is_none()
        .then(|| "Your browser cannot make a preview.".into());
    Ok(Picked {
        file: Source::New(Rc::new(bytes), kind.file_name()),
        preview,
        why,
    })
}

/// A file that Freenet has. One that a board does not show can still be linked to.
async fn linked(link: &str) -> Result<Picked, String> {
    let (address, name) = read_link(link).ok_or("This is not a link to a file on Freenet.")?;
    let bytes = fetch(&path(&address, name)).await;
    let bytes = bytes.map_err(|_| "Freenet cannot find this file.")?;
    let file = Source::Old(File {
        address,
        name: name.into(),
        hash: Id::new(blake3::hash(&bytes).into()),
    });
    let checked = picked(bytes).await;
    Ok(match checked {
        Ok(checked) => Picked { file, ..checked },
        Err(why) => Picked {
            file,
            preview: None,
            why: Some(why),
        },
    })
}

type Preview = (Rc<Vec<u8>>, String);

fn with_address(preview: Option<Vec<u8>>) -> Result<Option<Preview>, String> {
    let Some(preview) = preview else {
        return Ok(None);
    };
    let address = source(&preview, "image/webp").map_err(|_| "Your browser is out of memory.")?;
    Ok(Some((Rc::new(preview), address)))
}

const SENDS_FILE: &str = "Sending the file ...";
const SENDS_POST: &str = "Sending the post ...";

fn submit(session: Session, shown: Shown, board: Board, thread: Option<Id>) {
    session.change(thread, |w| {
        w.draft.nickname = session.nickname.peek().clone();
        let file = w.file.is_some() && w.signed.is_none();
        (w.busy, w.wrong) = (Some(if file { SENDS_FILE } else { SENDS_POST }), None);
    });
    spawn_forever(async move {
        match send_writing(session, shown, &board, thread).await {
            Ok(post) => {
                session.writings.clone().write().remove(&thread);
                let here = Route::parse(&window().location().hash().unwrap_or_default());
                let stayed = match here {
                    Some(Route::New) => thread.is_none(),
                    Some(Route::Thread { thread: here, .. }) => thread == Some(here),
                    _ => false,
                };
                if stayed {
                    let _ = window()
                        .location()
                        .set_hash(&Route::to_post(&post).to_string());
                }
            }
            Err(why) => session.change(thread, |w| (w.busy, w.wrong) = (None, Some(why))),
        }
    });
}

async fn send_writing(
    session: Session,
    shown: Shown,
    board: &Board,
    thread: Option<Id>,
) -> Result<PostRef, String> {
    let writing = session.writings.peek().get(&thread).cloned();
    let Writing {
        mut draft,
        file,
        signed,
        ..
    } = writing.unwrap_or_default();
    let by = session.signer().await?;
    let mut node = Node::connect(&server()).await?;
    let post = match signed {
        Some(post) => post,
        None => {
            let known = posts_here(shown, thread);
            // First without the file, so that no file is sent for a post that cannot be.
            draft.body(&by.pass, thread, &known, crate::now())?;
            if let Some(file) = file {
                draft.attachment = Some(attach(file).await?);
            }
            let body = draft.body(&by.pass, thread, &known, crate::now())?;
            by.sign_post(body).await?
        }
    };
    session.change(thread, |w| {
        (w.busy, w.signed) = (Some(SENDS_POST), Some(post.clone()));
    });

    send(&mut node, board, code, &post).await?;
    let post_id = post.post_id();
    Ok(PostRef {
        post_id,
        thread_id: thread.unwrap_or(post_id),
    })
}

/// Sends the file and its preview at the same time.
async fn attach(file: Picked) -> Result<Attachment, String> {
    let preview = async {
        Ok(match &file.preview {
            Some((bytes, _)) => Some(send_alone(bytes, "preview.webp").await?),
            None => None,
        })
    };
    let file = async {
        match &file.file {
            Source::New(bytes, name) => send_alone(bytes, name).await,
            Source::Old(file) => Ok(file.clone()),
        }
    };
    let (preview, file) = try_join(preview, file).await?;
    Ok(Attachment { file, preview })
}

/// An error does not say which change it is about, so each file has a connection of its own.
async fn send_alone(file: &[u8], name: &str) -> Result<File, String> {
    send_file(&mut Node::connect(&server()).await?, file, name).await
}

/// What `>>` can mean: the posts of this thread, and then those of the others that were read.
fn posts_here(shown: Shown, thread: Option<Id>) -> Vec<PostRef> {
    let threads = shown.threads.peek();
    let mut found: Vec<_> = threads.iter().collect();
    found.sort_by_key(|(id, _)| (Some(**id) != thread, **id));
    let posts = found.into_iter().filter_map(|(_, found)| match found {
        Lookup::Found(page) => Some(&page.posts),
        _ => None,
    });
    posts.flatten().map(|post| post.at).collect()
}
