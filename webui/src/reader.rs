//! Keeps a connection to the node, and reads what the page wants. When the connection
//! breaks, it connects again and reads again.

use crate::{list::on_page, version};
use dioxus::prelude::*;
use freechan_client::{
    deliver, listing, profile, thread_page, weights, Answers, Board, Gathered, Id, List, Listing,
    Node, Place, Profile, ProfileBox, ReputationBox, Route, Row, ThreadBox, ThreadPage, Weights,
};
use freechan_common::v2::PostRef;
use freenet_stdlib::prelude::ContractInstanceId;
use futures::{
    channel::mpsc::{self, UnboundedSender},
    future::{select, Either},
    stream, StreamExt,
};
use std::{
    collections::{HashMap, HashSet},
    pin::pin,
};

/// How long the weights of the votes stay as they are, in seconds. A full reputation box has 4.5 MB.
const WEIGHTS_STAY: i64 = 600;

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
    /// The box of the member who is logged in shall get what the front page has of them.
    Fill(Id),
}

#[derive(Clone, PartialEq)]
pub struct Found {
    pub profile: Profile,
    /// Whether the box of the member has answered too, and not only the front page.
    pub whole: bool,
}

/// What was read so far.
#[derive(Clone, Copy, PartialEq)]
pub struct Shown {
    pub lists: Signal<HashMap<List, Lookup<Listing>>>,
    pub threads: Signal<HashMap<Id, Lookup<ThreadPage>>>,
    pub members: Signal<HashMap<Id, Lookup<Found>>>,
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
            members: use_signal(HashMap::new),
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

    /// A thread, if it was read.
    pub fn thread(&self, thread: Id) -> Option<ThreadPage> {
        match self.threads.read().get(&thread) {
            Some(Lookup::Found(page)) => Some(page.clone()),
            _ => None,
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
            Route::Member { member, .. } => {
                if self.members.peek().get(member) == Some(&Lookup::Missing) {
                    self.members.write().insert(*member, Lookup::Reading);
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
        let mut members = shown.members.write();
        members.retain(|_, member| *member != Lookup::Reading);
        drop(members);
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
        members: HashMap::new(),
        reputation: Gathered::new(board, ReputationBox),
        weighed: 0,
        weights: Weights::default(),
        asked: HashMap::new(),
        front: Default::default(),
        fill: None,
        followed: None,
        opened: HashSet::new(),
        listed: None,
        looked: HashSet::new(),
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
                    pages.opened.insert(post.thread_id);
                    pages.ask_thread(&mut node, post.thread_id, false).await?;
                }
            }
            Some(Want::Fill(member)) => {
                pages.fill = Some(member);
                pages.fill(&mut node).await?;
            }
            None => {}
        }

        let mut wants = stream::select(&mut *wanted, &mut carried);
        let (address, contents, changed) = match select(pin!(node.answer()), wants.next()).await {
            Either::Left((answer, _)) => answer?,
            Either::Right((next, _)) => {
                want = Some(next.ok_or("the page is closed")?);
                continue;
            }
        };
        if own == Some(address) {
            *shown.versions.write() += 1;
        } else {
            // When a reader leaves at once, Freenet can take the end of following before its start. Only for a
            // change, or the same could happen to a page that was read before and that the reader opens now.
            if changed && pages.followed != Some(address) {
                node.unfollow(&address).await?;
            }
            pages.answer(address, contents.as_deref());
            pages.look(&mut node).await?;
            pages.fill(&mut node).await?;
        }
    }
}

#[derive(Clone)]
enum Asked {
    List(List),
    Thread(Id),
    Member(Id),
    Reputation,
}

/// What each page is made of: its box and, after a move, the older ones.
struct Pages<'a> {
    board: &'a Board,
    shown: Shown,
    lists: HashMap<List, Gathered<List>>,
    threads: HashMap<Id, Gathered<ThreadBox>>,
    members: HashMap<Id, Gathered<ProfileBox>>,
    reputation: Gathered<ReputationBox>,
    /// When we last asked for it.
    weighed: i64,
    weights: Weights,
    asked: HashMap<ContractInstanceId, Asked>,
    /// What is on it. Its bans count everywhere.
    front: <List as Place>::Held,
    /// The member whose box is looked after once the front page is there.
    fill: Option<Id>,
    /// The box of the page that is open, if new posts appear by themselves.
    followed: Option<ContractInstanceId>,
    /// Threads that the reader has seen. Of the others, a list only needs the votes, so nothing of them is
    /// carried.
    opened: HashSet<Id>,
    /// The list that is open.
    listed: Option<Route>,
    /// The threads on it that were asked for since the reader came.
    looked: HashSet<Id>,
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
            // What the member writes now comes to the front page first.
            Some(Route::Member { .. }) => Some(*self.board.list(&List::Front).id()),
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
        self.listed = page.cloned();
        self.looked.clear();
        match page {
            Some(Route::List { list, .. }) => self.ask_list(node, list.clone(), live).await?,
            Some(Route::Member { member, .. }) => {
                self.ask_list(node, List::Front, live).await?;
                self.ask_member(node, *member).await?;
            }
            Some(Route::Thread { thread, .. }) => {
                self.opened.insert(*thread);
                self.ask_thread(node, *thread, live).await?;
            }
            Some(Route::New) | None => {}
        }
        if crate::now() - self.weighed >= WEIGHTS_STAY {
            self.weighed = crate::now();
            self.reputation.ask_again();
            for address in self.reputation.addresses() {
                self.asked.insert(address, Asked::Reputation);
            }
            ask(node, self.reputation.addresses(), false).await?;
        }
        self.look(node).await
    }

    /// Reads the threads on the list that is open, once, for their votes and titles.
    async fn look(&mut self, node: &mut Node) -> Result<(), String> {
        let threads = |rows, page| on_page(rows, page).map(|row: &Row| row.thread).collect();
        let there: Vec<Id> = match &self.listed {
            Some(Route::List { list, page }) => match self.shown.lists.peek().get(list) {
                Some(Lookup::Found(found)) => threads(&found.threads[..], *page),
                _ => return Ok(()),
            },
            Some(Route::Member {
                member,
                replies,
                page,
            }) => match self.shown.members.peek().get(member) {
                Some(Lookup::Found(found)) if *replies => {
                    let answers = Answers::by_thread(on_page(&found.profile.replies, *page));
                    answers.iter().map(|one| one.thread).collect()
                }
                Some(Lookup::Found(found)) => threads(&found.profile.threads[..], *page),
                _ => return Ok(()),
            },
            _ => return Ok(()),
        };
        for thread in there {
            if self.looked.insert(thread) {
                self.ask_thread(node, thread, false).await?;
            }
        }
        Ok(())
    }

    /// Once, and only if the front page has something of the member.
    async fn fill(&mut self, node: &mut Node) -> Result<(), String> {
        if !self.knows_bans() {
            return Ok(());
        }
        let Some(member) = self.fill.take() else {
            return Ok(());
        };
        let mut notes = self.front.notes.values();
        match notes.any(|note| note.head.author == member) {
            true => self.ask_member(node, member).await,
            false => Ok(()),
        }
    }

    async fn ask_member(&mut self, node: &mut Node, member: Id) -> Result<(), String> {
        let mut members = self.shown.members.write();
        members.entry(member).or_insert(Lookup::Reading);
        drop(members);
        let new = || Gathered::new(self.board, ProfileBox(member));
        let boxes = self.members.entry(member).or_insert_with(new);
        boxes.ask_again();
        for address in boxes.addresses() {
            self.asked.insert(address, Asked::Member(member));
        }
        ask(node, boxes.addresses(), false).await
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
                let before = (self.knows_bans(), self.front.moderation.clone());
                self.show_list(&list);
                let changed = before != (self.knows_bans(), self.front.moderation.clone());
                if changed {
                    // Now that the bans are known.
                    let lists: Vec<List> = self.lists.keys().cloned().collect();
                    lists
                        .iter()
                        .filter(|l| **l != list)
                        .for_each(|l| self.show_list(l));
                    self.show_threads();
                    self.weigh();
                }
                if let (List::Front, Some(Route::Member { member, .. })) = (&list, &self.listed) {
                    self.show_member(*member);
                }
            }
            Some(Asked::Thread(thread)) => {
                let boxes = self.threads.get_mut(&thread).expect("it was asked for");
                boxes.answer(&from, contents.and_then(read));
                self.show_thread(thread);
            }
            Some(Asked::Member(member)) => {
                let boxes = self.members.get_mut(&member).expect("it was asked for");
                boxes.answer(&from, contents.and_then(read));
                self.show_member(member);
            }
            Some(Asked::Reputation) => {
                self.reputation.answer(&from, contents.and_then(read));
                self.weigh();
            }
            None => {}
        }
    }

    /// Works out how much votes weigh, and shows the threads again if that has changed.
    fn weigh(&mut self) {
        let found = self.reputation.whole(self.board, &self.front.moderation);
        let Some((held, missing)) = found else { return };
        let new = weights(&held);
        if self.knows_bans() {
            let again = Some(&self.again);
            carry(self.board, &mut self.reputation, held, missing, again);
        }
        if new != self.weights {
            self.weights = new;
            self.show_threads();
        }
    }

    fn show_threads(&mut self) {
        let threads: Vec<Id> = self.threads.keys().copied().collect();
        threads.into_iter().for_each(|t| self.show_thread(t));
    }

    fn show_list(&mut self, list: &List) {
        let boxes = &self.lists[list];
        let found = boxes.whole(self.board, &self.front.moderation);
        let lookup = match &found {
            Some((index, _)) => Lookup::Found(listing(index, crate::now())),
            None if boxes.is_complete() => Lookup::Missing,
            None => return,
        };
        self.shown.lists.write().insert(list.clone(), lookup);
        if let Some((index, missing)) = found {
            if *list == List::Front {
                self.front = index.clone();
            }
            let ready = match list {
                List::Front => self.lists[list].is_complete(),
                _ => self.knows_bans(),
            };
            if ready {
                let boxes = self.lists.get_mut(list).expect("it was just there");
                carry(self.board, boxes, index, missing, Some(&self.again));
            }
        }
    }

    fn show_thread(&mut self, thread: Id) {
        let boxes = &self.threads[&thread];
        let found = boxes.whole(self.board, &self.front.moderation);
        let page = found
            .as_ref()
            .and_then(|(held, _)| thread_page(thread, held, &self.weights));
        let lookup = match page {
            Some(page) => Lookup::Found(page),
            None if boxes.is_complete() => Lookup::Missing,
            None => return,
        };
        self.shown.threads.write().insert(thread, lookup);
        if let Some((held, missing)) =
            found.filter(|_| self.knows_bans() && self.opened.contains(&thread))
        {
            let boxes = self.threads.get_mut(&thread).expect("it was just there");
            carry(self.board, boxes, held, missing, Some(&self.again));
        }
    }

    /// From the front page at first, because Freenet looks long for a box that nobody has made yet.
    fn show_member(&mut self, member: Id) {
        // On a slow connection the page can be open before its box was asked for.
        let Some(boxes) = self.members.get_mut(&member) else {
            return;
        };
        let found = boxes.with_front(self.board, &self.front);
        let whole = boxes.is_complete();
        let profile = found
            .as_ref()
            .and_then(|(held, _)| profile(held, crate::now()));
        let lookup = match profile {
            Some(profile) => Lookup::Found(Found { profile, whole }),
            None if whole && self.lists[&List::Front].is_complete() => Lookup::Missing,
            None => return,
        };
        self.shown.members.write().insert(member, lookup);
        if let Some((held, missing)) = found.filter(|_| self.knows_bans()) {
            let boxes = self.members.get_mut(&member).expect("it was just there");
            carry(self.board, boxes, held, missing, None);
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
/// page tries again. `again` is for a page that follows the box, and can do so only once it is there.
fn carry<P: Place + Clone + 'static>(
    board: &Board,
    boxes: &mut Gathered<P>,
    whole: P::Held,
    missing: Option<P::Held>,
    again: Option<&UnboundedSender<Want>>,
) {
    let Some(missing) = missing else { return };
    let again = again.filter(|_| !boxes.is_there()).cloned();
    boxes.sent(whole);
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
