//! Keeps a whole board on one Freenet node, for as long as this runs.
//!
//! A node keeps, and keeps up to date, only what somebody follows through it. This follows every
//! box of the board: the lists, and from them each thread, profile and attached file. It needs no
//! keys, and changes nothing on the board. It prints the address of each box that it finds, so that
//! another node can be compared with this one.

use freechan_client::{read, Board, List, Node, Place, ProfileBox, ThreadBox, MAX_FILE};
use freechan_common::v2::Note;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_user_shard::UserShardState;
use freenet_stdlib::prelude::ContractInstanceId;
use futures::future::select_all;
use std::{
    collections::{HashMap, VecDeque},
    convert::Infallible,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

/// Questions that may wait for an answer at the same time. Freenet searches for a missing box for
/// a minute or more, and that must not hold up the others.
const OPEN: usize = 32;
/// Then a question counts as lost, until the next round.
const PATIENCE: Duration = Duration::from_secs(120);
/// Freenet allows 500.
const BOXES_PER_CONNECTION: usize = 400;
/// How often to ask again for the lists, threads and profiles that were not there. The node may
/// have had no connection yet.
const RETRY: Duration = Duration::from_secs(300);
/// After so many of these, ask again for everything but the files that are there. A busy node
/// drops news.
const RETRIES_IN_A_ROUND: u32 = 12;
/// Then start from nothing, to forget the files of members who were banned and of posts that were
/// hidden.
const LIFE: Duration = Duration::from_secs(24 * 3600);
/// A box of a file holds a little more than the file.
const MAX_BOX: usize = MAX_FILE + 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    List,
    Profile,
    Thread,
    File,
}

struct Followed {
    kind: Kind,
    /// Its place in `Annals::boards`.
    of: usize,
    connection: usize,
    found: bool,
}

struct Annals {
    /// The board, and then as it was before each move. What nobody has opened since is still in the
    /// older boxes.
    boards: Vec<Board>,
    boxes: HashMap<ContractInstanceId, Followed>,
    /// To ask for.
    waiting: VecDeque<ContractInstanceId>,
    /// Files wait in a line of their own. Members can attach any number that do not exist, and after
    /// a move many threads can be missing. Neither may hold up the other.
    files: VecDeque<ContractInstanceId>,
    file_next: bool,
}

impl Annals {
    fn new(board: &Board) -> Self {
        Self {
            boards: [board.clone()].into_iter().chain(board.before()).collect(),
            boxes: HashMap::new(),
            waiting: VecDeque::new(),
            files: VecDeque::new(),
            file_next: false,
        }
    }

    /// Adds a box of the present board, and the one from before a move if an older box led to it.
    fn add(&mut self, kind: Kind, of: usize, place: &impl Place) {
        for of in [of, 0] {
            let address = *place.address(&self.boards[of]).id();
            self.add_address(kind, of, address);
        }
    }

    fn add_address(&mut self, kind: Kind, of: usize, address: ContractInstanceId) {
        let connection = match self.boxes.get(&address) {
            // Anyone can attach the address of a thread as if it were a file.
            Some(b) if b.kind == Kind::File && kind != Kind::File => b.connection,
            Some(_) => return,
            None => self.boxes.len() / BOXES_PER_CONNECTION,
        };
        let new = Followed {
            kind,
            of,
            connection,
            found: false,
        };
        self.boxes.insert(address, new);
        match kind {
            Kind::File => self.files.push_back(address),
            _ => self.waiting.push_front(address),
        }
    }

    fn ask_again(&mut self, all: bool) {
        if all {
            self.waiting.clear();
            self.files.clear();
        }
        for (address, b) in &self.boxes {
            match b.kind {
                Kind::File if all && !b.found => self.files.push_back(*address),
                Kind::File => {}
                _ if all => self.waiting.push_front(*address),
                _ if !b.found && !self.waiting.contains(address) => {
                    self.waiting.push_back(*address)
                }
                _ => {}
            }
        }
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let months = self.boards[0].months(now).into_iter().map(List::Archive);
        let lists: Vec<List> = [List::Front].into_iter().chain(months).collect();
        for of in 0..self.boards.len() {
            for list in &lists {
                self.add(Kind::List, of, list);
            }
        }
    }

    /// Takes from both lines in turn.
    fn next(&mut self) -> Option<ContractInstanceId> {
        self.file_next = !self.file_next;
        let (first, second) = match self.file_next {
            true => (&mut self.files, &mut self.waiting),
            false => (&mut self.waiting, &mut self.files),
        };
        first.pop_front().or_else(|| second.pop_front())
    }

    /// Finds the boxes that this one leads to.
    fn learn(
        &mut self,
        address: ContractInstanceId,
        contents: Option<&[u8]>,
    ) -> Result<(), String> {
        let Some(followed) = self.boxes.get_mut(&address) else {
            return Ok(());
        };
        let (new, of) = (!followed.found, followed.of);
        followed.found = contents.is_some();
        let Some(contents) = contents else {
            return Ok(());
        };
        if new {
            println!("{:?} {address}", followed.kind);
        }
        match followed.kind {
            Kind::List => {
                let list: IndexState = read(contents)?;
                for tag in list.tags.iter().flat_map(|list| &list.tags) {
                    self.add(Kind::List, of, &List::Tag(tag.clone()));
                }
                self.add_notes(of, list.notes.values());
            }
            Kind::Profile => {
                let profile: UserShardState = read(contents)?;
                self.add_notes(of, profile.notes.values());
            }
            Kind::Thread => {
                let thread: ThreadShardState = read(contents)?;
                for post in thread.op.iter().chain(thread.replies.values()) {
                    self.add(Kind::Profile, of, &ProfileBox(post.body.author));
                    let shown = !thread.moderation.is_hidden(&post.post_id());
                    for file in post.body.attachment.iter().filter(|_| shown) {
                        for file in [&file.file].into_iter().chain(&file.preview) {
                            let address = ContractInstanceId::new(file.address.into_array());
                            self.add_address(Kind::File, of, address);
                        }
                    }
                }
            }
            Kind::File => {}
        }
        Ok(())
    }

    fn add_notes<'n>(&mut self, of: usize, notes: impl Iterator<Item = &'n Note>) {
        for note in notes {
            self.add(Kind::Thread, of, &ThreadBox(note.thread_id()));
            self.add(Kind::Profile, of, &ProfileBox(note.head.author));
        }
    }

    fn is_too_large(&self, address: &ContractInstanceId, contents: Option<&[u8]>) -> bool {
        let file = self
            .boxes
            .get(address)
            .is_some_and(|b| b.kind == Kind::File);
        file && contents.is_some_and(|contents| contents.len() > MAX_BOX)
    }

    fn missing(&self) -> usize {
        self.boxes.values().filter(|b| !b.found).count()
    }

    fn report(&self) -> String {
        let count = |kind| self.boxes.values().filter(|b| b.kind == kind).count();
        format!(
            "following {} lists, {} threads, {} profiles and {} files; Freenet cannot find {} of them",
            count(Kind::List),
            count(Kind::Thread),
            count(Kind::Profile),
            count(Kind::File),
            self.missing()
        )
    }
}

async fn follow(server: &str, board: &Board) -> Result<Infallible, String> {
    let mut annals = Annals::new(board);
    let mut connections: Vec<Node> = vec![];
    let mut open: HashMap<ContractInstanceId, Instant> = HashMap::new();
    let started = Instant::now();
    let mut retries: u32 = 0;
    let mut reported = None;
    let mut failures = 0;
    let mut last_failure = String::new();
    loop {
        if started.elapsed() > LIFE {
            return Err("a day has passed".into());
        }
        if started.elapsed() >= RETRY * retries {
            let all = retries.is_multiple_of(RETRIES_IN_A_ROUND);
            annals.ask_again(all);
            retries += 1;
            if all {
                reported = None;
            }
        }
        let late = open.extract_if(|_, asked| asked.elapsed() >= PATIENCE);
        let late: Vec<_> = late.map(|(address, _)| address).collect();
        for address in &late {
            if let Some(b) = annals.boxes.get_mut(address) {
                b.found = false;
            }
        }
        if !late.is_empty() {
            eprintln!("no answer about {} boxes", late.len());
        }
        while open.len() < OPEN {
            let Some(address) = annals.next() else {
                break;
            };
            let connection = annals.boxes[&address].connection;
            while connections.len() <= connection {
                connections.push(Node::connect(server).await?);
            }
            connections[connection].follow(&address).await?;
            open.insert(address, Instant::now());
        }
        let now = Some((annals.boxes.len(), annals.missing()));
        if open.is_empty() && reported != now {
            println!("{}", annals.report());
            reported = now;
        }

        let answers = connections.iter_mut().map(|node| Box::pin(node.answer()));
        let Ok((answer, ..)) = timeout(Duration::from_secs(10), select_all(answers)).await else {
            continue;
        };
        let learned = match answer {
            Ok((address, contents)) => {
                open.remove(&address);
                if annals.is_too_large(&address, contents.as_deref()) {
                    let connection = annals.boxes[&address].connection;
                    connections[connection].unfollow(&address).await?;
                }
                annals.learn(address, contents.as_deref())
            }
            Err(why) => Err(why),
        };
        // One box that fails must not stop the others, but a closed connection only fails.
        match learned {
            Ok(()) => failures = 0,
            Err(why) if failures == 2 * OPEN => return Err(why),
            Err(why) => {
                failures += 1;
                if why != last_failure {
                    eprintln!("{why}");
                    last_failure = why;
                }
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [host, board] = &args[..] else {
        return Err("usage: freechan-annals <host:port of the node> <board.json>".into());
    };
    let board = std::fs::read_to_string(board).map_err(|e| format!("{board}: {e}"))?;
    let board = Board::from_json(&board)?;
    loop {
        let Err(why) = follow(&format!("http://{host}"), &board).await;
        eprintln!("starting again: {why}");
        sleep(Duration::from_secs(10)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freechan_client::Id;
    use freechan_common::v2::{pack, Attachment, File};
    use freechan_tools::{hide, tag_list, testing::*};

    #[test]
    fn it_finds_every_box_but_the_files_of_hidden_posts() {
        let board = board();
        let file = |n| File {
            address: Id::new([n; 32]),
            name: "image.avif".into(),
            hash: Id::new([n; 32]),
        };
        let with_file = |mut post: freechan_common::v2::PostV2, by: u8, n| {
            post.body.attachment = Some(Attachment {
                file: file(n),
                preview: Some(file(n + 1)),
            });
            member(by).write(post.body)
        };
        let first = with_file(first_post(&member(1), "first", 1, &["books"]), 1, 10);
        let id = first.post_id();
        let hidden = with_file(reply(&member(2), id, "hidden", 2), 2, 20);
        let mut thread = ThreadShardState {
            op: Some(first.clone()),
            replies: [(hidden.post_id(), hidden.clone())].into(),
            ..Default::default()
        };
        let record = hide(&admin(), hidden.post_id(), 3, "a test");
        thread.moderation.hidden.insert(hidden.post_id(), record);
        let front = IndexState {
            notes: [(id, first.note())].into(),
            tags: Some(tag_list(&admin(), 1, &["books"])),
            ..Default::default()
        };

        let mut annals = Annals::new(&board);
        let front_page = *board.list(&List::Front).id();
        annals.ask_again(true);
        assert!(annals.boxes.contains_key(&front_page));
        annals.learn(front_page, Some(&pack(&front))).unwrap();
        let books = *board.list(&List::Tag("books".into())).id();
        assert!(annals.boxes[&books].kind == Kind::List);
        annals
            .learn(*board.thread(id).id(), Some(&pack(&thread)))
            .unwrap();
        for by in [1, 2] {
            let profile = *board.profile(member(by).id()).id();
            assert!(annals.boxes[&profile].kind == Kind::Profile);
        }
        let mut files: Vec<_> = annals
            .boxes
            .iter()
            .filter(|(_, b)| b.kind == Kind::File)
            .collect();
        files.sort_by_key(|(address, _)| address.as_bytes().to_vec());
        let files: Vec<u8> = files
            .iter()
            .map(|(address, _)| address.as_bytes()[0])
            .collect();
        assert_eq!(files, [10, 11]);

        // A file never changes, so once found it is not asked for again.
        annals
            .learn(ContractInstanceId::new([10; 32]), Some(&[]))
            .unwrap();
        annals.ask_again(true);
        assert!(!annals.files.contains(&ContractInstanceId::new([10; 32])));
        assert!(annals.files.contains(&ContractInstanceId::new([11; 32])));
    }

    #[test]
    fn it_follows_the_boxes_from_before_a_move_too() {
        let old = board();
        let new = Board {
            contracts: freechan_client::Contracts {
                index: "11111111111111111111111111111112".into(),
                thread: "11111111111111111111111111111112".into(),
                ..old.contracts.clone()
            },
            earlier: vec![old.contracts.clone()],
            ..board()
        };
        let mut annals = Annals::new(&new);
        annals.ask_again(true);
        let [before, after] = [&old, &new].map(|b| *b.list(&List::Front).id());
        assert!(annals.boxes.contains_key(&before) && annals.boxes.contains_key(&after));
        // The first thread was there before the move, and nobody has opened it since.
        let threads = [1, 2].map(|t| first_post(&member(t), "text", t.into(), &["books"]).note());
        let front = |note: &Note| IndexState {
            notes: [(note.post_id(), note.clone())].into(),
            ..Default::default()
        };
        annals
            .learn(before, Some(&pack(&front(&threads[0]))))
            .unwrap();
        annals
            .learn(after, Some(&pack(&front(&threads[1]))))
            .unwrap();
        let known = |board: &Board, t: usize| {
            let address = board.thread(threads[t].post_id());
            annals.boxes.contains_key(address.id())
        };
        assert_eq!([known(&old, 0), known(&new, 0)], [true, true]);
        assert_eq!([known(&old, 1), known(&new, 1)], [false, true]);
    }

    #[test]
    fn a_post_cannot_pass_off_a_thread_as_a_file() {
        let board = board();
        let mut annals = Annals::new(&board);
        let place = ThreadBox(Id::new([7; 32]));
        let thread = *board.thread(place.0).id();
        annals.add_address(Kind::File, 0, thread);
        annals.learn(thread, Some(&[])).unwrap();
        annals.waiting.clear();
        annals.add(Kind::Thread, 0, &place);
        assert!(annals.boxes[&thread].kind == Kind::Thread);
        assert_eq!(annals.waiting, [thread]);

        // The other way round, a file cannot take the place of a thread either.
        annals.add_address(Kind::File, 0, thread);
        assert!(annals.boxes[&thread].kind == Kind::Thread);
    }

    #[test]
    fn missing_files_and_threads_do_not_hold_up_each_other() {
        let board = board();
        let mut annals = Annals::new(&board);
        let file = |n| ContractInstanceId::new([n; 32]);
        for n in 0..100 {
            annals.add_address(Kind::File, 0, file(n));
        }
        let threads: Vec<_> = (0..100).map(|n| ThreadBox(Id::new([n; 32]))).collect();
        for place in &threads {
            annals.add(Kind::Thread, 0, place);
        }
        let thread = *board.thread(threads[0].0).id();
        // Each hour all of them are asked for again.
        for _ in 0..3 {
            annals.ask_again(true);
            let taken: Vec<_> = (0..100).filter_map(|_| annals.next()).collect();
            let files = taken.iter().filter(|a| annals.boxes[*a].kind == Kind::File);
            assert_eq!(files.count(), 50);
        }
        // In between, only the threads.
        annals.files.clear();
        annals.waiting.clear();
        annals.ask_again(false);
        assert!(annals.waiting.contains(&thread) && annals.files.is_empty());
        // When one line is empty, the other goes on.
        assert!(annals.next().is_some() && annals.next().is_some());

        let large = vec![0; MAX_BOX + 1];
        assert!(annals.is_too_large(&file(1), Some(&large)));
        assert!(!annals.is_too_large(&file(1), Some(&large[1..])));
        assert!(!annals.is_too_large(&thread, Some(&large)));
    }
}
