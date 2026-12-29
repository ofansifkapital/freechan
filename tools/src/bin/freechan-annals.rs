//! Keeps a whole board on one Freenet node, for as long as this runs.
//!
//! A node keeps, and keeps up to date, only what somebody follows through it. This follows every
//! box of the board: the reputation box, the lists, and from them each thread, profile and attached
//! file. It needs no keys, and changes nothing on the board. It prints the address of each box that
//! it finds, so that another node can be compared with this one.

use freechan_client::{
    is_full, read, Board, List, Node, Place, ProfileBox, ReputationBox, Route, ThreadBox, MAX_FILE,
};
use freechan_common::v2::Note;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_user_shard::UserShardState;
use freenet_stdlib::prelude::ContractInstanceId;
use futures::future::select_all;
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    convert::Infallible,
    mem::replace,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};

/// Questions of each line that may wait for an answer at the same time. Freenet searches for a
/// missing box for a minute or more.
const PLACES: usize = 16;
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
    Reputation,
    List,
    Profile,
    Thread,
    File,
}

/// Where a box waits to be asked for. Each line has places of its own, so that boxes which are missing
/// never hold up those that are there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Line {
    Likely,
    /// It was missing the last time, or perhaps nobody has carried it since a move.
    Doubtful,
    /// Members can attach any number that do not exist.
    File,
}

struct Followed {
    kind: Kind,
    line: Line,
    /// The places in `Annals::boards` of all that have this box. A move need not change every contract.
    of: BTreeSet<usize>,
    connection: usize,
    found: bool,
    /// A thread that the admin should close.
    full: bool,
}

struct Annals {
    /// The board, and then as it was before each move. What nobody has opened since is still in the
    /// older boxes.
    boards: Vec<Board>,
    boxes: HashMap<ContractInstanceId, Followed>,
    /// To ask for.
    lines: [(Line, VecDeque<ContractInstanceId>); 3],
    /// Asked for, and not answered yet.
    open: HashMap<ContractInstanceId, (Line, Instant)>,
}

impl Annals {
    fn new(board: &Board) -> Self {
        Self {
            boards: [board.clone()].into_iter().chain(board.before()).collect(),
            boxes: HashMap::new(),
            lines: [Line::Likely, Line::Doubtful, Line::File].map(|line| (line, VecDeque::new())),
            open: HashMap::new(),
        }
    }

    /// Adds a box of the present board, and the one from before a move if an older box led to it.
    fn add(&mut self, kind: Kind, of: impl IntoIterator<Item = usize>, place: &impl Place) {
        for of in of.into_iter().chain([0]) {
            let address = *place.address(&self.boards[of]).id();
            self.add_address(kind, of, address);
        }
    }

    fn add_address(&mut self, kind: Kind, of: usize, address: ContractInstanceId) {
        let connection = match self.boxes.get_mut(&address) {
            // Anyone can attach the address of a thread as if it were a file.
            Some(b) if b.kind == Kind::File && kind != Kind::File => b.connection,
            Some(b) => {
                b.of.insert(of);
                return;
            }
            None => self.boxes.len() / BOXES_PER_CONNECTION,
        };
        let line = match kind {
            Kind::File => Line::File,
            Kind::List | Kind::Reputation => Line::Likely,
            _ if of + 1 < self.boards.len() => Line::Doubtful,
            _ => Line::Likely,
        };
        let new = Followed {
            kind,
            line,
            of: [of].into(),
            connection,
            found: false,
            full: false,
        };
        self.boxes.insert(address, new);
        // Before those that were asked for already.
        self.line(line).push_front(address);
    }

    fn line(&mut self, line: Line) -> &mut VecDeque<ContractInstanceId> {
        &mut self.lines[line as usize].1
    }

    fn found(&mut self, address: &ContractInstanceId, found: bool) {
        if let Some(b) = self.boxes.get_mut(address) {
            b.found = found;
            b.line = match (b.kind, found) {
                (Kind::File, _) => Line::File,
                (_, true) => Line::Likely,
                (_, false) => Line::Doubtful,
            };
        }
    }

    fn ask_again(&mut self, all: bool) {
        let waiting = self.lines.iter().flat_map(|(_, line)| line);
        let waiting: HashSet<_> = waiting.chain(self.open.keys()).copied().collect();
        // At the end, or some would never have their turn.
        for (address, b) in &self.boxes {
            let again = match b.kind {
                Kind::File => all && !b.found,
                _ => all || !b.found,
            };
            if again && !waiting.contains(address) {
                let line = &mut self.lines[b.line as usize].1;
                match b.kind {
                    // They are few, and lead to all else.
                    Kind::List | Kind::Reputation => line.push_front(*address),
                    _ => line.push_back(*address),
                }
            }
        }
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let months = self.boards[0].months(now).into_iter().map(List::Archive);
        let lists: Vec<List> = [List::Front].into_iter().chain(months).collect();
        for of in 0..self.boards.len() {
            for list in &lists {
                self.add(Kind::List, [of], list);
            }
            if ReputationBox.exists(&self.boards[of]) {
                self.add(Kind::Reputation, [of], &ReputationBox);
            }
        }
    }

    /// The next box to ask for, if a line has one and a place for it.
    fn next(&mut self) -> Option<ContractInstanceId> {
        for (line, waiting) in &mut self.lines {
            let taken = self.open.values().filter(|(of, _)| of == line).count();
            if taken < PLACES {
                if let Some(address) = waiting.pop_front() {
                    self.open.insert(address, (*line, Instant::now()));
                    return Some(address);
                }
            }
        }
        None
    }

    /// Finds the boxes that this one leads to.
    fn learn(
        &mut self,
        address: ContractInstanceId,
        contents: Option<&[u8]>,
    ) -> Result<(), String> {
        self.open.remove(&address);
        let Some(followed) = self.boxes.get(&address) else {
            return Ok(());
        };
        let (new, of, kind) = (!followed.found, followed.of.clone(), followed.kind);
        self.found(&address, contents.is_some());
        let Some(contents) = contents else {
            return Ok(());
        };
        if new {
            println!("{kind:?} {address}");
        }
        match kind {
            Kind::List => {
                let list: IndexState = read(contents)?;
                for tag in list.tags.iter().flat_map(|list| &list.tags) {
                    self.add(Kind::List, of.clone(), &List::Tag(tag.clone()));
                }
                self.add_notes(&of, list.notes.values());
            }
            Kind::Profile => {
                let profile: UserShardState = read(contents)?;
                self.add_notes(&of, profile.notes.values());
            }
            Kind::Thread => {
                let thread: ThreadShardState = read(contents)?;
                let full = of.contains(&0) && is_full(&thread) && thread.closed.is_none();
                let known = self
                    .boxes
                    .get_mut(&address)
                    .map(|b| replace(&mut b.full, full));
                if let Some(first) = thread.op.as_ref().filter(|_| full && known == Some(false)) {
                    let (thread, post) = (first.post_id(), None);
                    println!("full, to be closed: {}", Route::Thread { thread, post });
                }
                for post in thread.op.iter().chain(thread.replies.values()) {
                    self.add(Kind::Profile, of.clone(), &ProfileBox(post.body.author));
                    let shown = !thread.moderation.is_hidden(&post.post_id());
                    for file in post.body.attachment.iter().filter(|_| shown) {
                        for file in [&file.file].into_iter().chain(&file.preview) {
                            let address = ContractInstanceId::new(file.address.into_array());
                            self.add_address(Kind::File, 0, address);
                        }
                    }
                }
            }
            Kind::File | Kind::Reputation => {}
        }
        Ok(())
    }

    fn add_notes<'n>(&mut self, of: &BTreeSet<usize>, notes: impl Iterator<Item = &'n Note>) {
        for note in notes {
            self.add(Kind::Thread, of.clone(), &ThreadBox(note.thread_id()));
            self.add(Kind::Profile, of.clone(), &ProfileBox(note.head.author));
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
        let open = &mut annals.open;
        let late = open.extract_if(|_, (_, asked)| asked.elapsed() >= PATIENCE);
        let late: Vec<_> = late.map(|(address, _)| address).collect();
        for address in &late {
            annals.found(address, false);
        }
        if !late.is_empty() {
            eprintln!("no answer about {} boxes", late.len());
        }
        while let Some(address) = annals.next() {
            let connection = annals.boxes[&address].connection;
            while connections.len() <= connection {
                connections.push(Node::connect(server).await?);
            }
            connections[connection].follow(&address).await?;
        }
        let now = Some((annals.boxes.len(), annals.missing()));
        if annals.open.is_empty() && reported != now {
            println!("{}", annals.report());
            reported = now;
        }

        let answers = connections.iter_mut().map(|node| Box::pin(node.answer()));
        let Ok((answer, ..)) = timeout(Duration::from_secs(10), select_all(answers)).await else {
            continue;
        };
        let learned = match answer {
            Ok((address, contents)) => {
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
            Err(why) if failures == 4 * PLACES => return Err(why),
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
    use freechan_tools::{close, hide, tag_list, testing::*};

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
        while annals.next().is_some() {}
        for (n, contents) in [(10, Some(&[][..])), (11, None)] {
            annals
                .learn(ContractInstanceId::new([n; 32]), contents)
                .unwrap();
        }
        annals.ask_again(true);
        assert_eq!(
            *annals.line(Line::File),
            [ContractInstanceId::new([11; 32])]
        );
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

    /// A move need not change every contract, so an old list can have the address of the new one.
    #[test]
    fn it_finds_old_threads_when_only_their_contract_changed() {
        let board = |thread: char, earlier| Board {
            contracts: freechan_client::Contracts {
                thread: format!("1111111111111111111111111111111{thread}"),
                ..board().contracts
            },
            earlier,
            ..board()
        };
        let [first, second] = ['2', '3'].map(|thread| board(thread, vec![]));
        let earlier = vec![second.contracts.clone(), first.contracts.clone()];
        let new = board('4', earlier);
        let mut annals = Annals::new(&new);
        annals.ask_again(true);
        let note = first_post(&member(1), "text", 1, &["books"]).note();
        let front = IndexState {
            notes: [(note.post_id(), note.clone())].into(),
            ..Default::default()
        };
        let address = *new.list(&List::Front).id();
        annals.learn(address, Some(&pack(&front))).unwrap();
        for board in [&new, &second, &first] {
            let thread = board.thread(note.post_id());
            assert!(annals.boxes.contains_key(thread.id()));
        }
    }

    #[test]
    fn it_reports_a_full_thread_until_it_is_closed() {
        let board = board();
        let first = first_post(&member(1), "first", 1, &["books"]);
        let id = first.post_id();
        let replies = (0..499).map(|n| reply(&member(2), id, "text", n));
        let mut thread = ThreadShardState {
            op: Some(first),
            replies: replies.map(|r| (r.post_id(), r)).collect(),
            ..Default::default()
        };
        let mut annals = Annals::new(&board);
        annals.add(Kind::Thread, [0], &ThreadBox(id));
        let address = *board.thread(id).id();
        let mut full = |thread: &ThreadShardState| {
            annals.learn(address, Some(&pack(thread))).unwrap();
            annals.boxes[&address].full
        };
        assert!(full(&thread));
        thread.closed = Some(close(&admin(), &id, 1, &[]));
        assert!(!full(&thread));
        thread.closed = None;
        thread.replies.pop_first();
        assert!(!full(&thread));
    }

    /// Right after a move, the new front page is not there yet, and it leads to all new threads.
    #[test]
    fn a_list_that_was_missing_is_asked_for_before_threads_that_were() {
        let new = Board {
            began: freechan_tools::now(),
            ..board()
        };
        let mut annals = Annals::new(&new);
        annals.ask_again(true);
        for n in 0..100 {
            annals.add(Kind::Thread, [0], &ThreadBox(Id::new([n; 32])));
        }
        while let Some(address) = annals.next() {
            annals.learn(address, None).unwrap();
        }
        annals.ask_again(false);
        let front = *new.list(&List::Front).id();
        let first = annals.line(Line::Doubtful).iter().take(PLACES);
        assert!(first.copied().any(|address| address == front));
    }

    #[test]
    fn a_post_cannot_pass_off_a_thread_as_a_file() {
        let board = board();
        let mut annals = Annals::new(&board);
        let place = ThreadBox(Id::new([7; 32]));
        let thread = *board.thread(place.0).id();
        annals.add_address(Kind::File, 0, thread);
        annals.learn(thread, Some(&[])).unwrap();
        annals.add(Kind::Thread, [0], &place);
        assert!(annals.boxes[&thread].kind == Kind::Thread);
        assert_eq!(*annals.line(Line::Likely), [thread]);

        // The other way round, a file cannot take the place of a thread either.
        annals.add_address(Kind::File, 0, thread);
        assert!(annals.boxes[&thread].kind == Kind::Thread);
    }

    #[test]
    fn missing_boxes_do_not_hold_up_others_and_all_have_their_turn() {
        let old = board();
        let new = Board {
            contracts: freechan_client::Contracts {
                thread: "11111111111111111111111111111112".into(),
                ..old.contracts.clone()
            },
            earlier: vec![old.contracts.clone()],
            ..board()
        };
        let mut annals = Annals::new(&new);
        let file = |n| ContractInstanceId::new([n; 32]);
        for n in 0..100 {
            annals.add_address(Kind::File, 0, file(n));
            // Nobody has opened these since the move, so only the old box is there.
            annals.add(Kind::Thread, [1], &ThreadBox(Id::new([n; 32])));
        }
        let (mut there, mut missing) = (HashSet::new(), HashSet::new());
        for round in 0..14 {
            // Nothing that is missing was answered yet.
            while let Some(address) = annals.next() {
                if annals.boxes[&address].of.contains(&1) {
                    annals.found(&address, true);
                    annals.open.remove(&address);
                    there.insert(address);
                } else {
                    missing.insert(address);
                }
            }
            assert_eq!((there.len(), annals.open.len()), (100, 2 * PLACES));
            for address in annals.open.keys().copied().collect::<Vec<_>>() {
                annals.learn(address, None).unwrap();
            }
            annals.ask_again(round % 2 == 0);
            // The lists.
            annals.line(Line::Likely).retain(|a| there.contains(a));
        }
        assert_eq!(missing.len(), 200);
    }

    #[test]
    fn a_file_that_is_too_large_is_not_kept() {
        let board = board();
        let mut annals = Annals::new(&board);
        let (file, place) = (
            ContractInstanceId::new([1; 32]),
            ThreadBox(Id::new([7; 32])),
        );
        annals.add_address(Kind::File, 0, file);
        annals.add(Kind::Thread, [0], &place);
        let large = vec![0; MAX_BOX + 1];
        assert!(annals.is_too_large(&file, Some(&large)));
        assert!(!annals.is_too_large(&file, Some(&large[1..])));
        assert!(!annals.is_too_large(board.thread(place.0).id(), Some(&large)));
    }
}
