//! The buttons to vote for and against a post, and what goes out after a click.

use crate::{code, compose::Session, now, server};
use dioxus::{core::spawn_forever, prelude::*};
use freechan_client::{judge, vote, Board, Id, Node, Score, Tally};
use freechan_common::v2::PostRef;
use gloo_timers::future::TimeoutFuture;
use std::collections::{HashMap, VecDeque};

/// How often to try the reputation box, 5 s apart. What is left goes along with the next vote.
const TRIES: usize = 5;

type Choice = Option<bool>;
/// And what the page showed at the click.
type Chosen = (Choice, Choice);

#[derive(Clone, PartialEq)]
enum State {
    Waits,
    Received,
    Wrong(String),
}

/// What the member did in this tab.
#[derive(Clone, Copy)]
pub struct Votes {
    /// By post. The page may still show an older ballot.
    chosen: Signal<HashMap<Id, Chosen>>,
    states: Signal<HashMap<Id, State>>,
    /// One after the other, because each new ballot builds on the last. With what was chosen before,
    /// for when it fails.
    queue: Signal<VecDeque<(PostRef, Choice, Option<Chosen>)>>,
    tally: Signal<Tally>,
    busy: Signal<bool>,
}

impl Votes {
    pub fn provide() {
        let votes = Self {
            chosen: use_signal(HashMap::new),
            states: use_signal(HashMap::new),
            queue: use_signal(VecDeque::new),
            tally: use_signal(Tally::default),
            busy: use_signal(|| false),
        };
        use_context_provider(|| votes);
    }

    /// Whether something is on its way.
    pub fn busy(self) -> bool {
        *self.busy.read()
    }

    pub fn forget(mut self) {
        self.chosen.write().clear();
        self.states.write().clear();
        self.tally.set(Tally::default());
    }

    /// The vote of the member. `there` is the one on the page.
    pub fn choice(self, post: &Id, there: Choice) -> Choice {
        let chosen = self.chosen.read().get(post).copied();
        chosen.map_or(there, |(choice, _)| choice)
    }

    /// Forgets a choice when the page shows it, or something newer than at the click. So the page also
    /// shows what another tab changes.
    fn settle(mut self, post: Id, there: Choice) {
        let waits = self.states.read().get(&post) == Some(&State::Waits);
        let arrived = |(choice, seen): &Chosen| *choice == there || *seen != there;
        if !waits && self.chosen.peek().get(&post).is_some_and(arrived) {
            self.chosen.write().remove(&post);
        }
    }

    /// Whether to show only one line of a post: for the member as they voted, and otherwise by the
    /// votes of all.
    pub fn is_folded(self, post: &Id, there: Choice, score: &Score) -> bool {
        self.choice(post, there)
            .map_or(score.is_folded(), |good| !good)
    }

    /// Shows this beside the buttons for a while.
    fn say(mut self, post: Id, state: State, milliseconds: u32) {
        self.states.write().insert(post, state.clone());
        spawn_forever(async move {
            TimeoutFuture::new(milliseconds).await;
            if self.states.peek().get(&post) == Some(&state) {
                self.states.write().remove(&post);
            }
        });
    }

    fn cast(mut self, session: Session, board: Board, at: PostRef, choice: Choice, there: Choice) {
        let post = at.post_id;
        let mut before = self.chosen.write().insert(post, (choice, there));
        self.states.write().insert(post, State::Waits);
        let mut queue = self.queue.write();
        // One that has not gone out yet need not.
        if let Some(i) = queue.iter().position(|(at, ..)| at.post_id == post) {
            before = queue.remove(i).and_then(|(.., before)| before);
        }
        queue.push_back((at, choice, before));
        drop(queue);
        if !self.busy.replace(true) {
            spawn_forever(async move {
                self.send(session, &board).await;
                self.busy.set(false);
            });
        }
    }

    async fn send(mut self, session: Session, board: &Board) {
        let by = session.signer().await;
        let mut tries = 0;
        // Nothing else changes it meanwhile.
        let mut tally = self.tally.peek().clone();
        loop {
            self.tally.set(tally.clone());
            let next = self.queue.write().pop_front();
            if let Some((at, choice, before)) = next {
                let sent = async {
                    let mut node = Node::connect(&server()).await?;
                    vote(
                        &mut node,
                        board,
                        code,
                        by.as_ref()?,
                        (&at, choice),
                        &mut tally,
                        now(),
                    )
                    .await
                };
                let sent = sent.await;
                // The member may have clicked again meanwhile.
                let same = |next: &(PostRef, _, _)| next.0.post_id == at.post_id;
                let next = self.queue.peek().iter().position(same);
                match (sent, next) {
                    (Ok(()), next) => {
                        tries = 0;
                        if next.is_none() {
                            self.say(at.post_id, State::Received, 1000);
                        }
                    }
                    // If that one fails too, this one must not stay on the page.
                    (Err(_), Some(next)) => self.queue.write()[next].2 = before,
                    (Err(why), None) => {
                        let mut chosen = self.chosen.write();
                        match before {
                            Some(before) => chosen.insert(at.post_id, before),
                            None => chosen.remove(&at.post_id),
                        };
                        drop(chosen);
                        self.say(at.post_id, State::Wrong(why), 10_000);
                    }
                }
                continue;
            }
            if tally.is_empty() || tries == TRIES {
                return;
            }
            let sent = async {
                let mut node = Node::connect(&server()).await?;
                judge(&mut node, board, code, by.as_ref()?, &mut tally, now()).await
            };
            if let Err(why) = sent.await {
                tries += 1;
                let why = format!("the reputation box did not take the vote: {why}");
                web_sys::console::warn_1(&why.into());
                TimeoutFuture::new(5000).await;
            }
        }
    }
}

/// `there` is the vote of the member on the page, and `own` is whether they wrote the post.
#[component]
pub fn Buttons(at: PostRef, score: Score, there: Option<bool>, own: bool) -> Element {
    let session = use_context::<Session>();
    let votes = use_context::<Votes>();
    let board = use_context::<Board>();
    let choice = votes.choice(&at.post_id, there);
    use_effect(use_reactive((&at.post_id, &there), move |(post, there)| {
        votes.settle(post, there)
    }));
    let state = votes.states.read().get(&at.post_id).cloned();
    let click = move |side: bool| {
        if session.member.peek().is_none() {
            let why = "log in to judge".to_string();
            return votes.say(at.post_id, State::Wrong(why), 4000);
        }
        let choice = (choice != Some(side)).then_some(side);
        votes.cast(session, board.clone(), at, choice, there);
    };
    let sides = [
        (true, "good post", "M3 10 L8 15 L17 5", score.good),
        (false, "junk", "M5 5 L15 15 M15 5 L5 15", score.junk),
    ];
    rsx! {
        span { class: "votes",
            match state {
                Some(State::Waits) => rsx! {
                    svg { class: "waits", role: "img", "aria-label": "Sending", view_box: "0 0 24 24",
                        circle { cx: "12", cy: "12", r: "10", stroke_width: "2", stroke_dasharray: "40 60" }
                    }
                },
                Some(State::Received) => rsx! { span { class: "received", role: "status", "received" } },
                Some(State::Wrong(why)) => rsx! { span { class: "wrong", role: "alert", "{why}" } },
                None => rsx! {},
            }
            for (side, name, path, number) in sides {
                button {
                    class: if side { "good" } else { "junk" },
                    title: if own { "your own post" } else { name },
                    "aria-label": name,
                    "aria-pressed": choice == Some(side),
                    disabled: own,
                    onclick: {
                        let click = click.clone();
                        move |_| click(side)
                    },
                    svg { view_box: "0 0 20 20", path { d: path, stroke_width: "3", stroke_linecap: "square" } }
                    if number > 0 {
                        "{number}"
                    }
                }
            }
        }
    }
}

/// All that is left of a post that is folded: its first letters.
#[component]
pub fn Folded(start: String, open: Signal<bool>, children: Element) -> Element {
    let start = freechan_client::plain(&start, 20);
    rsx! {
        p { class: "meta",
            "{start} "
            button { class: "fold", onclick: move |_| open.set(true), "(view hidden)" }
            " "
            {children}
        }
    }
}

/// Folds a post again.
#[component]
pub fn Fold(open: Signal<bool>) -> Element {
    rsx! {
        button { class: "fold", onclick: move |_| open.set(false), "(collapse hidden)" }
    }
}
