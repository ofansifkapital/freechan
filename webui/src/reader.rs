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
    channel::mpsc::{self, UnboundedSender},
    future::{select, Either},
    stream, StreamExt,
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
    /// The page that is open, once more.
    Again,
    /// For a look at it, while the page stays.
    Post(PostRef),
}

/// What was read so far.
#[derive(Clone, Copy, PartialEq)]
pub struct Shown {
    pub lists: Signal<HashMap<List, Lookup<Listing>>>,
    pub threads: Signal<HashMap<Id, Lookup<ThreadPage>>>,
    pub lost: Signal<bool>,
    /// Whether new posts appear by themselves.
    pub live: Signal<bool>,
    /// How often Freenet has told us what the box of the webUI holds.
    pub versions: Signal<usize>,
}

impl Shown {
    pub fn new() -> Self {
        Self {
            lists: use_signal(HashMap::new),
            threads: use_signal(HashMap::new),
            lost: use_signal(|| false),
            live: use_signal(|| true),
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
    let (again, mut carried) = mpsc::unbounded();
    let mut pages = Pages {
        board,
        shown,
        lists: HashMap::new(),
        threads: HashMap::new(),
        asked: HashMap::new(),
        bans: Moderation::default(),
        followed: None,
        again,
    };
    // Every page needs the tags of the board.
    pages.ask_list(&mut node, List::Front, false).await?;
    let own = version::own_box();
    if let Some(own) = &own {
        node.follow(own).await?;
    }
    let mut want = route.clone().map(Want::Page);
    loop {
        if let Some(Want::Page(page)) = &want {
            *route = Some(page.clone());
        }
        match want.take() {
            Some(Want::Page(_) | Want::Again) => pages.visit(&mut node, route.as_ref()).await?,
            Some(Want::Post(post)) => {
                let known = match shown.threads.peek().get(&post.thread_id) {
                    Some(Lookup::Reading) => true,
                    Some(Lookup::Found(page)) => page.find(&post.post_id[..]).is_some(),
                    _ => false,
                };
                if !known {
                    pages.ask_thread(&mut node, post.thread_id, false).await?;
                }
            }
            None => {}
        }

        let mut wants = stream::select(&mut *wanted, &mut carried);
        let (address, contents) = match select(pin!(node.answer()), wants.next()).await {
            Either::Left((answer, _)) => answer?,
            Either::Right((next, _)) => {
                want = Some(next.ok_or("the page is closed")?);
                continue;
            }
        };
        if own == Some(address) {
            *shown.versions.write() += 1;
        } else {
            // When a reader leaves at once, Freenet can take the end of following before its start.
            if pages.followed != Some(address) {
                node.unfollow(&address).await?;
            }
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
    /// The box of the page that is open, if new posts appear by themselves.
    followed: Option<ContractInstanceId>,
    /// To read the page again after something was carried: a box can be followed only once it is there.
    again: UnboundedSender<Want>,
}

impl Pages<'_> {
    /// Asks for this page, and follows its box from now on instead of the last one.
    async fn visit(&mut self, node: &mut Node, page: Option<&Route>) -> Result<(), String> {
        let live = *self.shown.live.peek();
        let open = match page {
            Some(Route::List { list, .. }) => Some(*self.board.list(list).id()),
            Some(Route::Thread { thread, .. }) => Some(*self.board.thread(*thread).id()),
            Some(Route::New) | None => None,
        };
        let open = open.filter(|_| live);
        if let Some(last) = self.followed.filter(|last| Some(*last) != open) {
            node.unfollow(&last).await?;
        }
        self.followed = open;
        let front = &self.lists[&List::Front];
        let on_front = matches!(page, Some(Route::List { list, .. }) if *list == List::Front);
        if !on_front && front.is_complete() && !front.is_there() {
            self.ask_list(node, List::Front, false).await?;
        }
        match page {
            Some(Route::List { list, .. }) => self.ask_list(node, list.clone(), live).await,
            Some(Route::Thread { thread, .. }) => self.ask_thread(node, *thread, live).await,
            Some(Route::New) | None => Ok(()),
        }
    }

    async fn ask_list(&mut self, node: &mut Node, list: List, live: bool) -> Result<(), String> {
        let new = || Gathered::new(self.board, list.clone());
        let boxes = self.lists.entry(list.clone()).or_insert_with(new);
        boxes.ask_again();
        for address in boxes.addresses() {
            self.asked.insert(address, Asked::List(list.clone()));
        }
        ask(node, boxes.addresses(), live).await
    }

    async fn ask_thread(&mut self, node: &mut Node, thread: Id, live: bool) -> Result<(), String> {
        let mut threads = self.shown.threads.write();
        let entry = threads.entry(thread).or_insert(Lookup::Reading);
        if *entry == Lookup::Missing {
            *entry = Lookup::Reading;
        }
        drop(threads);
        let new = || Gathered::new(self.board, ThreadBox(thread));
        let boxes = self.threads.entry(thread).or_insert_with(new);
        boxes.ask_again();
        for address in boxes.addresses() {
            self.asked.insert(address, Asked::Thread(thread));
        }
        ask(node, boxes.addresses(), live).await
    }

    fn answer(&mut self, from: ContractInstanceId, contents: Option<&[u8]>) {
        match self.asked.get(&from).cloned() {
            Some(Asked::List(list)) => {
                let boxes = self.lists.get_mut(&list).expect("it was asked for");
                boxes.answer(&from, contents.and_then(read));
                let before = (self.knows_bans(), self.bans.clone());
                self.show_list(&list);
                let changed = before != (self.knows_bans(), self.bans.clone());
                if changed && !self.board.earlier.is_empty() {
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
            let ready = match list {
                List::Front => self.lists[list].is_complete(),
                _ => self.knows_bans(),
            };
            if ready {
                let boxes = self.lists.get_mut(list).expect("it was just there");
                carry(self.board, boxes, index, missing, &self.again);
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
            carry(self.board, boxes, held, missing, &self.again);
        }
    }

    /// Without them, the posts of someone who was banned since a move could come back. If the new front
    /// page was not found, it is carried first and read again: others may have it.
    fn knows_bans(&self) -> bool {
        self.lists
            .get(&List::Front)
            .is_some_and(|front| front.is_there() && front.is_complete())
    }
}

/// Asks for these boxes, and follows the first of them if `live`.
async fn ask(
    node: &mut Node,
    boxes: impl Iterator<Item = ContractInstanceId>,
    live: bool,
) -> Result<(), String> {
    for (i, address) in boxes.enumerate() {
        match live && i == 0 {
            true => node.follow(&address).await?,
            false => node.ask(&address).await?,
        }
    }
    Ok(())
}

/// Sends what the new box lacks, on a connection of its own. After a failure, the next visit to the
/// page tries again.
fn carry<P: Place + Clone + 'static>(
    board: &Board,
    boxes: &mut Gathered<P>,
    whole: P::Held,
    missing: Option<P::Held>,
    again: &UnboundedSender<Want>,
) {
    let Some(missing) = missing else { return };
    let again = (!boxes.is_there()).then(|| again.clone());
    if again.is_none() {
        let new = boxes.addresses().next().expect("a page has a box");
        boxes.answer(&new, Some(whole));
    }
    let (board, place) = (board.clone(), boxes.place.clone());
    wasm_bindgen_futures::spawn_local(async move {
        let sent = async {
            let mut node = Node::connect(&crate::server()).await?;
            deliver(&mut node, &board, &crate::code, &place, &missing).await
        };
        match (sent.await, again) {
            (Ok(()), Some(again)) => drop(again.unbounded_send(Want::Again)),
            (Ok(()), None) => {}
            (Err(why), _) => {
                web_sys::console::warn_1(&format!("nothing was carried: {why}").into())
            }
        }
    });
}

fn read<T: serde::de::DeserializeOwned>(contents: &[u8]) -> Option<T> {
    freechan_client::read(contents).ok()
}
