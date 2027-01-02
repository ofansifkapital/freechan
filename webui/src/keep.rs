//! Keeping threads and the posts of a member in the reader's own node, after a click on "Keep". And the pages
//! that everyone keeps.

use crate::{
    attachment::fetch_up_to,
    code,
    reader::{Lookup, Shown},
    server,
    version::own_box,
};
use dioxus::{core::spawn_forever, prelude::*};
use freechan_client::{
    Board, Chosen, Id, Keeper, List, Node, ProfileBox, Progress, ReputationBox, ThreadBox,
};
use freechan_common::v2::Attachment;
use gloo_timers::future::TimeoutFuture;
use std::collections::{HashMap, HashSet};

/// How often to try again when something fails, 10 s apart. After that, the next visit does it.
const TRIES: usize = 3;
/// What somebody can choose to keep.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Choice {
    Thread(Id),
    Member(Id),
}

impl Choice {
    /// The tooltip of the button.
    fn explained(self) -> String {
        let (this, these) = match self {
            Self::Thread(_) => ("this thread and its files, also when this page is closed", "threads"),
            Self::Member(_) => (
                "this page, also when it is closed: the title and the first lines of each post, but \
                not the whole posts or their files",
                "lists",
            ),
        };
        format!(
            "Your own Freenet node keeps {this}. \
            Other nodes, and other Freenet apps that you open, may find out which {these} you keep, and that can weaken your mask. \
            Freenet cannot fully undo this yet: after another click, your node adds nothing new, but it still \
            holds what it has, and others may still find out."
        )
    }
}

#[derive(Clone, PartialEq)]
enum State {
    No,
    Starting,
    Kept(Progress),
    LettingGo,
    /// The last click did not work: whether it is kept all the same, and why.
    Wrong(bool, String),
}

impl State {
    fn is_kept(&self) -> bool {
        matches!(self, Self::Kept(_) | Self::Wrong(true, _))
    }
}

/// Something to do for one of them.
#[derive(Clone, Copy, Default)]
struct Todo {
    /// After a click: whether to keep it. Otherwise only what the page has changed.
    choice: Option<bool>,
    /// How often this has failed.
    tries: usize,
}

/// What this tab knows about each one that was opened.
#[derive(Clone, Copy)]
pub struct Keeping {
    shown: Shown,
    states: Signal<HashMap<Choice, State>>,
    /// Done one after the other for each, or an update could bring back what a click let go of.
    todo: Signal<HashMap<Choice, Todo>>,
    busy: Signal<HashSet<Choice>>,
}

async fn keeper() -> Result<Keeper, String> {
    let page = own_box().ok_or("This page does not come from a Freenet node.")?;
    Ok(Keeper::new(code("freechan-delegate").await?, Some(&page)))
}

async fn connect() -> Result<Node, String> {
    Node::connect(&server()).await
}

fn log(what: &str, why: &str) {
    web_sys::console::debug_1(&format!("{what}: {why}").into());
}

impl Keeping {
    pub fn provide(shown: Shown) {
        let keeping = Self {
            shown,
            states: use_signal(HashMap::new),
            todo: use_signal(HashMap::new),
            busy: use_signal(HashSet::new),
        };
        use_context_provider(|| keeping);
    }

    fn set(mut self, what: Choice, state: State) {
        self.states.write().insert(what, state);
    }

    /// The last click that waits.
    fn waits(self, what: Choice) -> Option<bool> {
        self.todo.peek().get(&what).and_then(|todo| todo.choice)
    }

    /// Whether a click is not done yet, or files are on their way.
    pub fn is_changing(self) -> bool {
        let states = self.states.read();
        let waits = |state: &State| matches!(state, State::Starting | State::LettingGo);
        !self.busy.read().is_empty() || states.values().any(waits)
    }

    /// The last click, if it is not done yet.
    fn clicked(self, what: Choice) -> Option<bool> {
        match self.states.peek().get(&what) {
            Some(State::Starting) => Some(true),
            Some(State::LettingGo) => Some(false),
            _ => None,
        }
    }

    fn ask(mut self, board: Board, what: Choice, tries: usize) {
        let new = Todo {
            choice: self.clicked(what),
            tries,
        };
        self.todo.write().insert(what, new);
        if !self.busy.write().insert(what) {
            return;
        }
        spawn_forever(async move {
            loop {
                let next = self.todo.write().remove(&what);
                let Some(next) = next else { break };
                if let Err(why) = self.work(&board, what, next.choice).await {
                    self.failed(&board, what, next, why).await;
                }
            }
            self.busy.write().remove(&what);
        });
    }

    async fn work(self, board: &Board, what: Choice, choice: Option<bool>) -> Result<(), String> {
        match what {
            Choice::Thread(id) => {
                let page = match self.shown.threads.peek().get(&id) {
                    Some(Lookup::Found(page)) => Some(page.attachments().cloned().collect()),
                    _ => None,
                };
                self.work_on(board, what, &ThreadBox(id), page, choice)
                    .await
            }
            Choice::Member(id) => {
                self.work_on(board, what, &ProfileBox(id), Some(vec![]), choice)
                    .await
            }
        }
    }

    /// `files` is `None` if the page is not there.
    async fn work_on(
        self,
        board: &Board,
        what: Choice,
        place: &impl Chosen,
        files: Option<Vec<Attachment>>,
        choice: Option<bool>,
    ) -> Result<(), String> {
        let (keeper, mut node) = (keeper().await?, connect().await?);
        let mut ended = None;
        if choice == Some(false) {
            keeper.let_go_of_chosen(&mut node, board, place).await?;
        } else {
            let files = files.ok_or("the page is not there now")?;
            let load = async |path: String, limit| fetch_up_to(&path, limit).await;
            let say = |progress| {
                let stop = self.waits(what) == Some(false);
                if !stop {
                    self.set(what, State::Kept(progress));
                }
                !stop
            };
            let begin = choice == Some(true);
            ended = keeper
                .keep_chosen(&mut node, board, place, &files, begin, &load, say)
                .await?;
        }
        if ended.is_none() && self.waits(what).is_none() {
            self.set(what, State::No);
        }
        Ok(())
    }

    /// What was done before it failed stays, so the next time does the rest.
    async fn failed(self, board: &Board, what: Choice, last: Todo, why: String) {
        log("something is not kept as it should be", &why);
        if self.waits(what).is_some() {
            return;
        }
        if last.tries < TRIES {
            let (board, tries) = (board.clone(), last.tries + 1);
            spawn_forever(async move {
                TimeoutFuture::new(10_000).await;
                self.ask(board, what, tries);
            });
        } else if let Some(choice) = last.choice {
            self.set(what, State::Wrong(!choice, why));
        }
    }

    fn click(self, board: Board, what: Choice) {
        let keep = !self.states.peek().get(&what).is_some_and(State::is_kept);
        self.set(
            what,
            if keep {
                State::Starting
            } else {
                State::LettingGo
            },
        );
        self.ask(board, what, 0);
    }
}

/// The button of a thread or a member.
#[component]
pub fn Keep(board: Board, what: Choice, files: Vec<Attachment>) -> Element {
    let keeping = use_context::<Keeping>();
    use_effect(use_reactive((&what, &files), {
        let board = board.clone();
        move |(what, _)| keeping.ask(board.clone(), what, 0)
    }));
    let state = keeping.states.read().get(&what).cloned();
    let Some(state) = state else {
        return rsx! {};
    };
    let kept = state.is_kept();
    let say = match &state {
        State::Starting => "keeping ...".into(),
        State::Kept(p) if p.kept + p.missing < p.of => {
            format!("{} of {} files", p.kept, p.of)
        }
        State::Kept(p) if p.missing > 0 => format!("files not found yet: {}", p.missing),
        State::Wrong(_, why) => why.clone(),
        _ => String::new(),
    };
    rsx! {
        span { class: "keep",
            if !say.is_empty() {
                span { role: "status", "{say}" }
            }
            button {
                title: what.explained(),
                "aria-pressed": kept,
                disabled: matches!(state, State::Starting | State::LettingGo),
                onclick: move |_| keeping.click(board.clone(), what),
                if kept { "Kept" } else { "Keep" }
            }
        }
    }
}

/// Keeps what everyone keeps: the webUI, the front page, the reputation box and the tag pages.
pub fn keep_pages(board: Board, shown: Shown) {
    let tags = use_memo(move || match shown.lists.read().get(&List::Front) {
        Some(Lookup::Found(front)) => {
            let mut tags: Vec<_> = front.tags.iter().map(|(tag, _)| tag.clone()).collect();
            tags.sort();
            Some(tags)
        }
        _ => None,
    });
    use_effect(move || {
        let Some(tags) = tags() else { return };
        let board = board.clone();
        spawn_forever(async move {
            let Ok(keeper) = keeper().await else { return };
            let done = async {
                let own = own_box().ok_or("not on Freenet")?;
                keeper.keep(&mut connect().await?, &own, &[]).await?;
                keeper
                    .keep_page(&mut connect().await?, &board, &List::Front)
                    .await?;
                keeper
                    .keep_page(&mut connect().await?, &board, &ReputationBox)
                    .await
            };
            let done: Result<(), String> = done.await;
            if let Err(why) = done {
                log("not kept", &why);
            }
            for tag in tags {
                let done = async {
                    let mut node = connect().await?;
                    keeper
                        .keep_page(&mut node, &board, &List::Tag(tag.clone()))
                        .await
                };
                // Without any thread, a tag has no page yet.
                if let Err(why) = done.await {
                    log(&format!("the page of {tag} is not kept"), &why);
                }
            }
        });
    });
}
