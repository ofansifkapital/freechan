//! Keeps a connection to the node, and reads what the page wants. When the connection
//! breaks, it connects again and reads again.

use dioxus::prelude::*;
use freechan_client::{front_page, thread_page, Board, FrontPage, Id, Node, Route, ThreadPage};
use freechan_common::v2::PostRef;
use freechan_index::ModeState;
use futures::{
    future::{select, Either},
    StreamExt,
};
use std::{collections::HashMap, pin::pin};

#[derive(Clone, PartialEq)]
pub enum Lookup<T> {
    Reading,
    Missing,
    Found(T),
}

pub enum Want {
    Page(Route),
    /// For a look at it, while the page stays.
    Post(PostRef),
}

/// What was read so far.
#[derive(Clone, Copy, PartialEq)]
pub struct Shown {
    pub front: Signal<Lookup<FrontPage>>,
    pub threads: Signal<HashMap<Id, Lookup<ThreadPage>>>,
    pub lost: Signal<bool>,
}

impl Shown {
    pub fn new() -> Self {
        Self {
            front: use_signal(|| Lookup::Reading),
            threads: use_signal(HashMap::new),
            lost: use_signal(|| false),
        }
    }

    /// Forgets what cannot show this page, so that nobody takes it for the answer.
    pub fn expect(mut self, route: &Route) {
        match route {
            Route::Front { .. } => {
                if *self.front.peek() == Lookup::Missing {
                    self.front.set(Lookup::Reading);
                }
            }
            Route::Thread { thread, post } => {
                let fits = match self.threads.peek().get(thread) {
                    Some(Lookup::Found(page)) => post.is_none_or(|post| page.find(&post).is_some()),
                    _ => false,
                };
                if !fits {
                    self.threads.write().insert(*thread, Lookup::Reading);
                }
            }
        }
    }
}

pub async fn follow(board: Board, mut wanted: UnboundedReceiver<Want>, mut shown: Shown) {
    let mut route = None;
    loop {
        let Err(why) = read_until_lost(&board, &mut route, &mut wanted, shown).await;
        web_sys::console::warn_1(&why.into());
        shown.lost.set(true);
        // These answers will not come any more.
        let mut threads = shown.threads.write();
        threads.retain(|_, thread| *thread != Lookup::Reading);
        drop(threads);
        gloo_timers::future::TimeoutFuture::new(2000).await;
    }
}

async fn read_until_lost(
    board: &Board,
    route: &mut Option<Route>,
    wanted: &mut UnboundedReceiver<Want>,
    mut shown: Shown,
) -> Result<std::convert::Infallible, String> {
    let server = crate::window().location().origin().unwrap_or_default();
    let mut node = Node::connect(&server).await?;
    shown.lost.set(false);
    let front = *board.front_page().id();
    let mut asked = HashMap::new();
    let mut want = route.clone().map(Want::Page);
    loop {
        let thread = match want.take() {
            Some(Want::Page(page)) => {
                *route = Some(page.clone());
                match page {
                    Route::Front { .. } => {
                        node.ask(&front).await?;
                        None
                    }
                    Route::Thread { thread, .. } => Some(thread),
                }
            }
            Some(Want::Post(post)) => {
                let known = match shown.threads.peek().get(&post.thread_id) {
                    Some(Lookup::Reading) => true,
                    Some(Lookup::Found(page)) => page.find(&post.post_id).is_some(),
                    _ => false,
                };
                (!known).then_some(post.thread_id)
            }
            None => None,
        };
        if let Some(thread) = thread {
            let address = *board.thread(thread).id();
            asked.insert(address, thread);
            let mut threads = shown.threads.write();
            let entry = threads.entry(thread).or_insert(Lookup::Reading);
            if *entry == Lookup::Missing {
                *entry = Lookup::Reading;
            }
            drop(threads);
            node.ask(&address).await?;
        }

        let (address, contents) = match select(pin!(node.answer()), wanted.next()).await {
            Either::Left((answer, _)) => answer?,
            Either::Right((next, _)) => {
                want = Some(next.ok_or("the page is closed")?);
                continue;
            }
        };
        if address == front {
            shown.front.set(match contents.as_deref().and_then(read) {
                Some(ModeState::Index(index)) => Lookup::Found(front_page(&index, crate::now())),
                _ => Lookup::Missing,
            });
        } else if let Some(thread) = asked.get(&address) {
            let state = contents.as_deref().and_then(read);
            let page = state.and_then(|state| thread_page(*thread, &state));
            let page = page.map_or(Lookup::Missing, Lookup::Found);
            shown.threads.write().insert(*thread, page);
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(contents: &[u8]) -> Option<T> {
    freechan_client::read(contents).ok()
}
