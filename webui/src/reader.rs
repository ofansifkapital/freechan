//! Keeps a connection to the node, and reads what the page wants. When the connection
//! breaks, it connects again and reads again.

use dioxus::prelude::*;
use freechan_client::{front_page, thread_page, Board, FrontPage, Node, Route, ThreadPage};
use freechan_index::ModeState;
use futures::{
    future::{select, Either},
    StreamExt,
};
use std::pin::pin;

#[derive(Clone, PartialEq)]
pub enum Lookup<T> {
    Reading,
    Missing,
    Found(T),
}

/// What was read last.
#[derive(Clone, Copy, PartialEq)]
pub struct Shown {
    pub front: Signal<Lookup<FrontPage>>,
    pub thread: Signal<Lookup<ThreadPage>>,
    pub lost: Signal<bool>,
}

impl Shown {
    pub fn new() -> Self {
        Self {
            front: use_signal(|| Lookup::Reading),
            thread: use_signal(|| Lookup::Reading),
            lost: use_signal(|| false),
        }
    }
}

pub async fn follow(board: Board, mut wanted: UnboundedReceiver<Route>, mut shown: Shown) {
    let Some(mut route) = wanted.next().await else {
        return;
    };
    loop {
        let Err(why) = read_until_lost(&board, &mut route, &mut wanted, shown).await;
        web_sys::console::warn_1(&why.into());
        shown.lost.set(true);
        gloo_timers::future::TimeoutFuture::new(2000).await;
    }
}

async fn read_until_lost(
    board: &Board,
    route: &mut Route,
    wanted: &mut UnboundedReceiver<Route>,
    mut shown: Shown,
) -> Result<std::convert::Infallible, String> {
    let host = crate::window().location().host().unwrap_or_default();
    let mut node = Node::connect(&host).await?;
    shown.lost.set(false);
    loop {
        let reading = async { read(&mut node, board, route, shown).await };
        let next = match select(pin!(reading), wanted.next()).await {
            Either::Left((done, _)) => done.map(|()| None)?,
            Either::Right((next, _)) => next,
        };
        if let Some(next) = next {
            *route = next;
            continue;
        }
        // Nothing to read. Listen, to notice when the connection breaks.
        loop {
            match select(pin!(node.receive()), wanted.next()).await {
                Either::Left((answer, _)) => drop(answer?),
                Either::Right((next, _)) => {
                    *route = next.ok_or("the page is closed")?;
                    break;
                }
            }
        }
    }
}

/// What was missing before says nothing about what is read now.
fn forget_missing<T: PartialEq + 'static>(mut lookup: Signal<Lookup<T>>) {
    if *lookup.peek() == Lookup::Missing {
        lookup.set(Lookup::Reading);
    }
}

async fn read(
    node: &mut Node,
    board: &Board,
    route: &Route,
    mut shown: Shown,
) -> Result<(), String> {
    match route {
        Route::Front { .. } => {
            forget_missing(shown.front);
            let found = match node.read(board.front_page().id()).await? {
                Some(ModeState::Index(index)) => Lookup::Found(front_page(&index)),
                _ => Lookup::Missing,
            };
            shown.front.set(found);
        }
        Route::Thread { thread, .. } => {
            forget_missing(shown.thread);
            let found = node.read(board.thread(*thread).id()).await?;
            let page = found.and_then(|state| thread_page(*thread, &state));
            shown
                .thread
                .set(page.map_or(Lookup::Missing, Lookup::Found));
        }
    }
    Ok(())
}
