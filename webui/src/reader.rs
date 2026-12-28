//! Keeps a connection to the node, and reads what the page wants. When the connection
//! breaks, it connects again and reads again.

use crate::version;
use dioxus::prelude::*;
use freechan_client::{
    deliver, listing, thread_page, Board, Gathered, Id, List, Listing, Node, Place, Route,
    ThreadBox, ThreadPage,
};
use freechan_common::v2::{Moderation, PostRef};
use freenet_stdlib::prelude::ContractInstanceId;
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
    /// How often Freenet has told us what the box of the webUI holds.
    pub versions: Signal<usize>,
}

impl Shown {
    pub fn new() -> Self {
        Self {
            lists: use_signal(HashMap::new),
            threads: use_signal(HashMap::new),
            lost: use_signal(|| false),
            versions: use_signal(|| 0),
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
    let mut node = Node::connect(&crate::server()).await?;
    shown.lost.set(false);
    let mut pages = Pages {
        board,
        shown,
        lists: HashMap::new(),
        threads: HashMap::new(),
        asked: HashMap::new(),
        bans: Moderation::default(),
    };
    // Every page needs the tags of the board.
    pages.ask_list(&mut node, List::Front).await?;
    let own = version::own_box();
    if let Some(own) = &own {
        node.follow(own).await?;
    }
    let mut want = route.clone().map(Want::Page);
    loop {
        let thread = match want.take() {
            Some(Want::Page(page)) => {
                *route = Some(page.clone());
                match page {
                    Route::New => None,
                    Route::List { list, .. } => {
                        pages.ask_list(&mut node, list).await?;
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
            let mut threads = shown.threads.write();
            let entry = threads.entry(thread).or_insert(Lookup::Reading);
            if *entry == Lookup::Missing {
                *entry = Lookup::Reading;
            }
            drop(threads);
            pages.ask_thread(&mut node, thread).await?;
        }

        let (address, contents) = match select(pin!(node.answer()), wanted.next()).await {
            Either::Left((answer, _)) => answer?,
            Either::Right((next, _)) => {
                want = Some(next.ok_or("the page is closed")?);
                continue;
            }
        };
        if own == Some(address) {
            *shown.versions.write() += 1;
        } else {
            pages.answer(address, contents.as_deref());
        }
    }
}

#[derive(Clone)]
enum Asked {
    List(List),
    Thread(Id),
}

/// What each page is made of: its box and, after a move, the older ones.
struct Pages<'a> {
    board: &'a Board,
    shown: Shown,
    lists: HashMap<List, Gathered<List>>,
    threads: HashMap<Id, Gathered<ThreadBox>>,
    asked: HashMap<ContractInstanceId, Asked>,
    /// Those of the front page.
    bans: Moderation,
}

impl Pages<'_> {
    async fn ask_list(&mut self, node: &mut Node, list: List) -> Result<(), String> {
        let new = || Gathered::new(self.board, list.clone());
        let boxes = self.lists.entry(list.clone()).or_insert_with(new);
        for address in boxes.addresses() {
            self.asked.insert(address, Asked::List(list.clone()));
            node.ask(&address).await?;
        }
        Ok(())
    }

    async fn ask_thread(&mut self, node: &mut Node, thread: Id) -> Result<(), String> {
        let new = || Gathered::new(self.board, ThreadBox(thread));
        let boxes = self.threads.entry(thread).or_insert_with(new);
        for address in boxes.addresses() {
            self.asked.insert(address, Asked::Thread(thread));
            node.ask(&address).await?;
        }
        Ok(())
    }

    fn answer(&mut self, from: ContractInstanceId, contents: Option<&[u8]>) {
        match self.asked.get(&from).cloned() {
            Some(Asked::List(list)) => {
                let boxes = self.lists.get_mut(&list).expect("it was asked for");
                boxes.answer(&from, contents.and_then(read));
                self.show_list(&list);
                if list == List::Front && !self.board.earlier.is_empty() {
                    // Now that the bans are known.
                    let lists: Vec<List> = self.lists.keys().cloned().collect();
                    lists
                        .iter()
                        .filter(|l| **l != list)
                        .for_each(|l| self.show_list(l));
                    let threads: Vec<Id> = self.threads.keys().copied().collect();
                    threads.into_iter().for_each(|t| self.show_thread(t));
                }
            }
            Some(Asked::Thread(thread)) => {
                let boxes = self.threads.get_mut(&thread).expect("it was asked for");
                boxes.answer(&from, contents.and_then(read));
                self.show_thread(thread);
            }
            None => {}
        }
    }

    fn show_list(&mut self, list: &List) {
        let boxes = &self.lists[list];
        let found = boxes.whole(self.board, &self.bans);
        let lookup = match &found {
            Some((index, _)) => Lookup::Found(listing(list, index, crate::now())),
            None if boxes.is_complete() => Lookup::Missing,
            None => return,
        };
        self.shown.lists.write().insert(list.clone(), lookup);
        if let Some((index, missing)) = found {
            if *list == List::Front {
                self.bans = index.moderation.clone();
            }
            if self.knows_bans() {
                let boxes = self.lists.get_mut(list).expect("it was just there");
                carry(self.board, boxes, index, missing);
            }
        }
    }

    fn show_thread(&mut self, thread: Id) {
        let boxes = &self.threads[&thread];
        let found = boxes.whole(self.board, &self.bans);
        let page = found
            .as_ref()
            .and_then(|(held, _)| thread_page(thread, held));
        let lookup = match page {
            Some(page) => Lookup::Found(page),
            None if boxes.is_complete() => Lookup::Missing,
            None => return,
        };
        self.shown.threads.write().insert(thread, lookup);
        if let Some((held, missing)) = found.filter(|_| self.knows_bans()) {
            let boxes = self.threads.get_mut(&thread).expect("it was just there");
            carry(self.board, boxes, held, missing);
        }
    }

    /// Without them, the posts of someone who was banned since a move could come back.
    fn knows_bans(&self) -> bool {
        self.lists
            .get(&List::Front)
            .is_some_and(Gathered::is_complete)
    }
}

/// Sends what the new box lacks, on a connection of its own. After a failure, the next visit to the
/// page tries again.
fn carry<P: Place + Clone + 'static>(
    board: &Board,
    boxes: &mut Gathered<P>,
    whole: P::Held,
    missing: Option<P::Held>,
) {
    let Some(missing) = missing else { return };
    let new = boxes.addresses().next().expect("a page has a box");
    boxes.answer(&new, Some(whole));
    let (board, place) = (board.clone(), boxes.place.clone());
    wasm_bindgen_futures::spawn_local(async move {
        let sent = async {
            let mut node = Node::connect(&crate::server()).await?;
            deliver(&mut node, &board, &crate::code, &place, &missing).await
        };
        if let Err(why) = sent.await {
            web_sys::console::warn_1(&format!("nothing was carried: {why}").into());
        }
    });
}

fn read<T: serde::de::DeserializeOwned>(contents: &[u8]) -> Option<T> {
    freechan_client::read(contents).ok()
}
