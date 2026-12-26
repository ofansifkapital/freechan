//! Keeps a whole board on one Freenet node, for as long as this runs.
//!
//! A node keeps, and keeps up to date, only what somebody follows through it. This follows every
//! box of the board: the lists, and from them each thread, profile and attached file. It needs no
//! keys, and changes nothing on the board.

use freechan_client::{read, Board, List, Node};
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
/// How often to ask again for everything but the files that are there. A busy node drops news.
const ROUND: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    List,
    Profile,
    Thread,
    File,
}

struct Followed {
    kind: Kind,
    connection: usize,
    found: bool,
}

struct Annals<'a> {
    board: &'a Board,
    boxes: HashMap<ContractInstanceId, Followed>,
    /// To ask for.
    waiting: VecDeque<ContractInstanceId>,
}

impl Annals<'_> {
    fn add(&mut self, kind: Kind, address: ContractInstanceId) {
        let connection = self.boxes.len() / BOXES_PER_CONNECTION;
        self.boxes.entry(address).or_insert_with(|| {
            self.waiting.push_back(address);
            Followed {
                kind,
                connection,
                found: false,
            }
        });
    }

    fn start_round(&mut self) {
        let again = self.boxes.iter();
        let mut again: Vec<_> = again
            .filter(|(_, b)| b.kind != Kind::File || !b.found)
            .collect();
        again.sort_by_key(|(_, b)| !b.found);
        self.waiting = again.into_iter().map(|(address, _)| *address).collect();
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() as i64;
        let months = self.board.months(now).into_iter().map(List::Archive);
        for list in [List::Front].into_iter().chain(months) {
            self.add(Kind::List, *self.board.list(&list).id());
        }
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
        followed.found = contents.is_some();
        let Some(contents) = contents else {
            return Ok(());
        };
        match followed.kind {
            Kind::List => {
                let list: IndexState = read(contents)?;
                for tag in list.tags.iter().flat_map(|list| &list.tags) {
                    self.add(Kind::List, *self.board.list(&List::Tag(tag.clone())).id());
                }
                self.add_notes(list.notes.values());
            }
            Kind::Profile => {
                let profile: UserShardState = read(contents)?;
                self.add_notes(profile.notes.values());
            }
            Kind::Thread => {
                let thread: ThreadShardState = read(contents)?;
                for post in thread.op.iter().chain(thread.replies.values()) {
                    self.add(Kind::Profile, *self.board.profile(post.body.author).id());
                    let shown = !thread.moderation.is_hidden(&post.post_id());
                    for file in post.body.attachment.iter().filter(|_| shown) {
                        for file in [&file.file].into_iter().chain(&file.preview) {
                            self.add(Kind::File, ContractInstanceId::new(file.address));
                        }
                    }
                }
            }
            Kind::File => {}
        }
        Ok(())
    }

    fn add_notes<'n>(&mut self, notes: impl Iterator<Item = &'n Note>) {
        for note in notes {
            self.add(Kind::Thread, *self.board.thread(note.thread_id()).id());
            self.add(Kind::Profile, *self.board.profile(note.head.author).id());
        }
    }

    fn report(&self) -> String {
        let count = |kind| self.boxes.values().filter(|b| b.kind == kind).count();
        format!(
            "following {} lists, {} threads, {} profiles and {} files; Freenet cannot find {} of them",
            count(Kind::List),
            count(Kind::Thread),
            count(Kind::Profile),
            count(Kind::File),
            self.boxes.values().filter(|b| !b.found).count()
        )
    }
}

async fn follow(server: &str, board: &Board) -> Result<Infallible, String> {
    let mut annals = Annals {
        board,
        boxes: HashMap::new(),
        waiting: VecDeque::new(),
    };
    let mut connections: Vec<Node> = vec![];
    let mut open: HashMap<ContractInstanceId, Instant> = HashMap::new();
    let mut next_round = Instant::now();
    let mut reported = 0;
    let mut failures = 0;
    let mut last_failure = String::new();
    loop {
        if next_round <= Instant::now() {
            annals.start_round();
            next_round = Instant::now() + ROUND;
            reported = 0;
        }
        open.retain(|_, asked| asked.elapsed() < PATIENCE);
        while open.len() < OPEN {
            let Some(address) = annals.waiting.pop_front() else {
                break;
            };
            let connection = annals.boxes[&address].connection;
            while connections.len() <= connection {
                connections.push(Node::connect(server).await?);
            }
            connections[connection].follow(&address).await?;
            open.insert(address, Instant::now());
        }
        if open.is_empty() && reported != annals.boxes.len() {
            println!("{}", annals.report());
            reported = annals.boxes.len();
        }

        let answers = connections.iter_mut().map(|node| Box::pin(node.answer()));
        let Ok((answer, ..)) = timeout(Duration::from_secs(10), select_all(answers)).await else {
            continue;
        };
        let learned = answer.and_then(|(address, contents)| {
            open.remove(&address);
            annals.learn(address, contents.as_deref())
        });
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
        return Err("usage: annals <host:port of the node> <board.json>".into());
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
    use freechan_common::v2::{pack, Attachment, File};
    use freechan_tools::{hide, public, tag_list, testing::*};

    fn board() -> Board {
        let code = "11111111111111111111111111111111".to_string();
        Board {
            name: String::new(),
            motto: String::new(),
            tag: "test".into(),
            admin: public(&admin()),
            issuer: cert(),
            index_code: code.clone(),
            thread_code: code.clone(),
            profile_code: code,
        }
    }

    #[test]
    fn it_finds_every_box_but_the_files_of_hidden_posts() {
        let board = board();
        let file = |n| File {
            address: [n; 32],
            name: "image.avif".into(),
            hash: [n; 32],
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

        let mut annals = Annals {
            board: &board,
            boxes: HashMap::new(),
            waiting: VecDeque::new(),
        };
        let front_page = *board.list(&List::Front).id();
        annals.start_round();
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
        annals.start_round();
        assert!(!annals.waiting.contains(&ContractInstanceId::new([10; 32])));
        assert!(annals.waiting.contains(&ContractInstanceId::new([11; 32])));
    }
}
