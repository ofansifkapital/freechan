//! Keeps a connection to the node, and reads what the page wants. When the connection
//! breaks, it connects again and reads again.

use dioxus::prelude::*;
use freechan_client::{listing, thread_page, Board, Id, List, Listing, Node, Route, ThreadPage};
use freechan_common::v2::PostRef;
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
    pub lists: Signal<HashMap<List, Lookup<Listing>>>,
    pub threads: Signal<HashMap<Id, Lookup<ThreadPage>>>,
    pub lost: Signal<bool>,
}

impl Shown {
    pub fn new() -> Self {
        Self {
            lists: use_signal(HashMap::new),
            threads: use_signal(HashMap::new),
            lost: use_signal(|| false),
        }
    }

    /// The tags of the board, with their number of threads. Empty until the front page is there.
    pub fn tags(&self) -> Vec<(String, usize)> {
        match self.lists.read().get(&List::Front) {
            Some(Lookup::Found(front)) => front.tags.clone(),
            _ => vec![],
        }
    }

    /// Forgets what cannot show this page, so that nobody takes it for the answer.
    pub fn expect(mut self, route: &Route) {
        match route {
            Route::New => {}
            Route::List { list, .. } => {
                if self.lists.peek().get(list) == Some(&Lookup::Missing) {
                    self.lists.write().insert(list.clone(), Lookup::Reading);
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
    let mut asked = HashMap::new();
    let front = *board.list(&List::Front).id();
    asked.insert(front, Asked::List(List::Front));
    // Every page needs the tags of the board.
    node.ask(&front).await?;
    let mut want = route.clone().map(Want::Page);
    loop {
        let thread = match want.take() {
            Some(Want::Page(page)) => {
                *route = Some(page.clone());
                match page {
                    Route::New => None,
                    Route::List { list, .. } => {
                        let address = *board.list(&list).id();
                        asked.insert(address, Asked::List(list));
                        node.ask(&address).await?;
                        None
                    }
                    Route::Thread { thread, .. } => Some(thread),
                }
            }
            Some(Want::Post(post)) => {
                let known = match shown.threads.peek().get(&post.thread_id) {
                    Some(Lookup::Reading) => true,
                    Some(Lookup::Found(page)) => page.find(&post.post_id[..]).is_some(),
                    _ => false,
                };
                (!known).then_some(post.thread_id)
            }
            None => None,
        };
        if let Some(thread) = thread {
            let address = *board.thread(thread).id();
            asked.insert(address, Asked::Thread(thread));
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
        match asked.get(&address) {
            Some(Asked::List(list)) => {
                let index = contents.as_deref().and_then(read);
                let found = index.map(|index| listing(list, &index, crate::now()));
                let found = found.map_or(Lookup::Missing, Lookup::Found);
                shown.lists.write().insert(list.clone(), found);
            }
            Some(Asked::Thread(thread)) => {
                let state = contents.as_deref().and_then(read);
                let page = state.and_then(|state| thread_page(*thread, &state));
                let page = page.map_or(Lookup::Missing, Lookup::Found);
                shown.threads.write().insert(*thread, page);
            }
            None => {}
        }
    }
}

enum Asked {
    List(List),
    Thread(Id),
}

fn read<T: serde::de::DeserializeOwned>(contents: &[u8]) -> Option<T> {
    freechan_client::read(contents).ok()
}
