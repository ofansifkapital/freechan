//! Runs a board, without its keys. It writes requests for the computer that has them, and sends
//! what comes back.

use freechan_client::{
    day, deliver, from_hex, hex, lists_with, read, Board, Id, List, Node, Route,
};
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{
    ban, end,
    keys::Public,
    new_key, now,
    request::{Action, Page, Request, Signed},
};
use freechan_user_shard::UserShardState;
use freenet_stdlib::prelude::{ContractCode, ContractInstanceId, WrappedContract};
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::{fs, path::Path, path::PathBuf, process::ExitCode};

const USAGE: &str = "usage:
  freechan-admin start <folder> <node> <public.json> <contracts> <name> <motto> <short name>
      writes the settings of a new board. <node> is like 127.0.0.1:7509, and <contracts> is the
      folder with the built contracts
  freechan-admin tags <folder> <tag>...               all tags of the board, not only the new ones
  freechan-admin hide <folder> <link> <reason>        hides a post
  freechan-admin ban <folder> <link> <reason>         bans the author of a post
  freechan-admin close <folder> <link>                closes a thread, and keeps the replies it has now
  freechan-admin page <folder>                        a new webUI, from page.tar.xz in the folder
  freechan-admin send <folder> <signed request>...    can be repeated";

/// From `freenet-core`, `crates/fdev/resources/website_contract.wasm`, unchanged. Another build of
/// it would give the webUI a new address.
const WEBSITE: &[u8] = include_bytes!("../../website-contract.wasm");

const PROGRAMS: [&str; 3] = ["index", "thread", "profile"];

/// The folder of a board, on the computer that is online.
struct Folder {
    path: PathBuf,
    board: Board,
    public: Public,
    /// The address of the Freenet node, so that a test board never meets the real network.
    node: String,
}

fn text(file: &Path) -> Result<String, String> {
    fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

fn write(file: &Path, contents: impl AsRef<[u8]>) -> Result<(), String> {
    fs::write(file, contents).map_err(|e| format!("{}: {e}", file.display()))
}

fn bytes(file: &Path) -> Result<Vec<u8>, String> {
    fs::read(file).map_err(|e| format!("{}: {e}", file.display()))
}

impl Folder {
    fn open(path: &str) -> Result<Self, String> {
        let path = PathBuf::from(path);
        Ok(Self {
            board: Board::from_json(&text(&path.join("board.json"))?)?,
            public: Public::read(&path.join("public.json"))?,
            node: text(&path.join("node"))?.trim().into(),
            path,
        })
    }

    async fn connect(&self) -> Result<Node, String> {
        Node::connect(&format!("http://{}", self.node)).await
    }

    fn code(&self, program: &str) -> Result<Vec<u8>, String> {
        bytes(
            &self
                .path
                .join("contracts")
                .join(program)
                .with_extension("wasm"),
        )
    }

    /// The box of the webUI.
    fn website(&self) -> WrappedContract {
        freechan_client::contract(WEBSITE, self.public.page.to_vec())
    }

    /// Shows a request, and writes it to a file.
    fn ask(&self, name: &str, action: Action) -> Result<(), String> {
        let admin = self.board.admin;
        let request = Request { admin, action };
        request.check(&self.public)?;
        // Each has a name of its own, so that nobody sends an old one by mistake.
        let folder = self.path.join("requests");
        fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let file = folder.join(format!("{name}-{}.request", now()));
        write(&file, pack(&request))?;
        println!("{}", request.describe());
        println!("Nothing has changed yet. Take this to the computer with the keys:");
        println!("  {}", file.display());
        Ok(())
    }

    async fn front(&self, node: &mut Node) -> Result<Option<IndexState>, String> {
        node.read(self.board.list(&List::Front).id()).await
    }

    async fn thread(&self, node: &mut Node, id: Id) -> Result<Option<ThreadShardState>, String> {
        node.read(self.board.thread(id).id()).await
    }

    /// Every list of the board. It says which are empty, or not found.
    async fn lists(&self, node: &mut Node) -> Result<Vec<(List, IndexState)>, String> {
        let front = self.front(node).await?;
        let front = front.ok_or("Freenet cannot find the front page")?;
        let tags = front.tags.iter().flat_map(|list| &list.tags);
        let tags = tags.cloned().map(List::Tag);
        let months = self.board.months(now()).into_iter().map(List::Archive);
        let others: Vec<List> = tags.chain(months).collect();
        let addresses: Vec<_> = others.iter().map(|l| *self.board.list(l).id()).collect();
        let found = node.read_all::<IndexState>(&addresses).await?;
        let found = found.into_iter().map(Option::unwrap_or_default);
        let mut lists = vec![(List::Front, front)];
        lists.extend(others.into_iter().zip(found));
        for (list, _) in lists.iter().filter(|(_, held)| held.notes.is_empty()) {
            println!("empty, or not found: {}", link(list));
        }
        Ok(lists)
    }

    /// The first note in any list for which this is true.
    async fn listed(
        &self,
        node: &mut Node,
        right: impl Fn(&Note) -> bool,
    ) -> Result<Option<Note>, String> {
        let lists = self.lists(node).await?;
        let mut notes = lists.iter().flat_map(|(_, held)| held.notes.values());
        Ok(notes.find(|n| right(n)).cloned())
    }

    /// The post that a link leads to, and its thread. Anyone can put a note in the lists without
    /// sending the post, and then there is only the note.
    async fn find(
        &self,
        node: &mut Node,
        link: &str,
    ) -> Result<(Option<ThreadShardState>, Note), String> {
        let link = link.split_once('#').map_or(link, |(_, link)| link);
        let Some(Route::Thread { thread, post }) = Route::parse(link) else {
            return Err("this is not the link of a post".into());
        };
        let start = post.map_or(thread.to_vec(), |post| post.to_vec());
        let right = |n: &Note| n.thread_id() == thread && n.post_id().starts_with(&start);
        let held = self.thread(node, thread).await?;
        let posts = held
            .iter()
            .flat_map(|h| h.op.iter().chain(h.replies.values()));
        if let Some(note) = posts.map(PostV2::note).find(right) {
            return Ok((held, note));
        }
        let note = self.listed(node, right).await?;
        Ok((held, note.ok_or("Freenet cannot find this post")?))
    }

    /// Every list, and every thread that they, this member's profile or an earlier ban name.
    async fn everything(&self, node: &mut Node, member: Id) -> Result<Everything, String> {
        let mut lists = self.lists(node).await?;
        let profile: Option<UserShardState> = node.read(self.board.profile(member).id()).await?;
        if profile.is_none() {
            println!("not found: the profile of this member");
        }
        let notes = lists.iter().flat_map(|(_, held)| held.notes.values());
        let notes = notes.chain(profile.iter().flat_map(|p| p.notes.values()));
        let notes: Vec<Note> = notes.cloned().collect();
        let mut ids: BTreeSet<Id> = notes.iter().map(Note::thread_id).collect();
        // A ban removes notes, and with them the only trace of a thread that it did not reach.
        let file = self.path.join("threads");
        if file.exists() {
            ids.extend(text(&file)?.lines().filter_map(from_hex::<32>));
        }
        let all: String = ids.iter().map(|id| hex(id) + "\n").collect();
        write(&file, all)?;

        let addresses: Vec<_> = ids.iter().map(|id| *self.board.thread(*id).id()).collect();
        let found = node.read_all::<ThreadShardState>(&addresses).await?;
        let mut threads = vec![];
        for (thread, held) in ids.into_iter().zip(found) {
            match held {
                Some(held) => threads.push((thread, held)),
                None => println!("not found: {}", Route::Thread { thread, post: None }),
            }
        }

        let first = threads.iter().filter_map(|(_, held)| held.op.as_ref());
        let first = first.map(PostV2::note).chain(notes);
        let others = other_months(&lists, first);
        let addresses: Vec<_> = others.iter().map(|l| *self.board.list(l).id()).collect();
        let found = node.read_all::<IndexState>(&addresses).await?;
        let found = others.into_iter().zip(found);
        lists.extend(found.filter_map(|(list, held)| Some((list, held?))));
        Ok(Everything { lists, threads })
    }

    /// The replies that a ban deletes, and the first posts of the threads that leave a list. The
    /// rules of the contracts say which.
    fn lost(&self, all: &Everything, member: Id) -> (Vec<Note>, Vec<Note>) {
        // Only for this. It is not signed with the key of the admin.
        let ban = DeltaPayload::Ban(ban(&new_key(), member, 0, ""));
        let mut gone: BTreeMap<Id, Note> = BTreeMap::new();
        for (list, held) in &all.lists {
            let after = settled(held, &ban, &self.board.index_params(list.page()));
            let left = held.notes.iter();
            let left = left.filter(|(id, _)| !after.notes.contains_key(*id));
            gone.extend(left.map(|(id, note)| (*id, note.clone())));
        }
        for (id, held) in &all.threads {
            let after = settled(held, &ban, &self.board.thread_params(*id));
            let left = held.replies.iter();
            let left = left.filter(|(id, _)| !after.replies.contains_key(*id));
            gone.extend(left.map(|(id, post)| (*id, post.note())));
        }
        let mut gone: Vec<Note> = gone.into_values().collect();
        gone.sort_by_key(|n| n.head.timestamp);
        let (unlisted, mut replies): (Vec<_>, Vec<_>) = gone.into_iter().partition(Note::is_op);
        // Replies by others only leave the list with their thread.
        replies.retain(|n| n.head.author == member);
        (replies, unlisted)
    }

    /// Adds a change to a list, and checks that it is there.
    async fn change_list(
        &self,
        node: &mut Node,
        list: &List,
        change: &DeltaPayload,
        done: impl Fn(&IndexState) -> bool,
    ) -> Result<(), String> {
        let (address, settings) = (self.board.list(list), self.board.index_params(list.page()));
        let code = async |program| self.code(program);
        let contents = IndexState::from_change(change.clone())?;
        let sent = deliver(node, &code, "index", address, &settings, &contents).await;
        self.confirm(node, &link(list).to_string(), sent, address.id(), done)
            .await
    }

    async fn change_profile(
        &self,
        node: &mut Node,
        member: Id,
        change: &DeltaPayload,
        done: impl Fn(&UserShardState) -> bool,
    ) -> Result<(), String> {
        let (address, settings) = (
            self.board.profile(member),
            self.board.profile_params(member),
        );
        let code = async |program| self.code(program);
        let contents = UserShardState::from_change(change.clone())?;
        let sent = deliver(node, &code, "profile", address, &settings, &contents).await;
        self.confirm(node, "the profile", sent, address.id(), done)
            .await
    }

    async fn change_thread(
        &self,
        node: &mut Node,
        thread: Id,
        change: &DeltaPayload,
        done: impl Fn(&ThreadShardState) -> bool,
    ) -> Result<(), String> {
        let address = self.board.thread(thread);
        // Never makes one: a thread without its first post is of no use.
        let contents = ThreadShardState::from_change(change.clone())?;
        let sent = node.update(address, pack(&contents)).await;
        let name = Route::Thread { thread, post: None }.to_string();
        self.confirm(node, &name, sent, address.id(), done).await
    }

    async fn confirm<T: DeserializeOwned>(
        &self,
        node: &mut Node,
        name: &str,
        sent: Result<(), String>,
        address: &ContractInstanceId,
        done: impl Fn(&T) -> bool,
    ) -> Result<(), String> {
        let failed = |why: String| format!("{name}: {why}");
        sent.map_err(failed)?;
        let held = node.read::<T>(address).await.map_err(failed)?;
        if !held.is_some_and(|held| done(&held)) {
            return Err(failed(
                "the change did not arrive, or a newer one counts".into(),
            ));
        }
        println!("done: {name}");
        Ok(())
    }

    /// Sends a signed request, and keeps bans and hidden posts in the folder `sent`, for boxes that
    /// are new or come back.
    async fn send_file(&self, file: &Path) -> Result<(), String> {
        let contents = bytes(file)?;
        let signed: Signed = read(&contents).map_err(|_| "this is not a signed request")?;
        println!("{}", signed.describe());
        if let Signed::Ban(_) | Signed::Hide(..) = signed {
            let folder = self.path.join("sent");
            fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
            let copy = folder.join(file.file_name().ok_or("this is not a file")?);
            write(&copy, contents)?;
        }
        self.send(signed).await
    }

    async fn send(&self, signed: Signed) -> Result<(), String> {
        let mut node = self.connect().await?;
        let node = &mut node;
        // One box that fails must not keep the change from the others.
        let mut failures = vec![];
        let mut note = |result: Result<(), String>| failures.extend(result.err());
        match signed {
            Signed::Tags(tags) => {
                let done = |held: &IndexState| held.tags.as_ref() == Some(&tags);
                let change = DeltaPayload::Tags(tags.clone());
                note(self.change_list(node, &List::Front, &change, done).await);
            }
            Signed::Hide(post, record) => {
                let id = record.post_id;
                let change = DeltaPayload::Tombstone(record);
                let own = post.thread_id();
                let held = self.thread(node, own).await?;
                let first = match held.and_then(|held| held.op) {
                    Some(first) => first.note(),
                    None if post.is_op() => *post.clone(),
                    None => {
                        let first = self.listed(node, |n| n.post_id() == own).await?;
                        first.unwrap_or_else(|| {
                            println!("not found: the first post, so its tag pages are unknown");
                            *post.clone()
                        })
                    }
                };
                // Threads that it quotes hold its note, but anyone can quote what is not there.
                let mut threads: BTreeSet<Id> =
                    post.head.post_refs.iter().map(|r| r.thread_id).collect();
                threads.insert(own);
                for thread in threads {
                    let done = |held: &ThreadShardState| held.moderation.is_hidden(&id);
                    match self.thread(node, thread).await {
                        Ok(Some(_)) => note(self.change_thread(node, thread, &change, done).await),
                        Ok(None) => println!("not found: {}", Route::Thread { thread, post: None }),
                        Err(why) => note(Err(why)),
                    }
                }
                // Also to tags that the board does not have now, but had or may get.
                for list in lists_with(&first, &first.head.tags) {
                    let done = |held: &IndexState| held.moderation.is_hidden(&id);
                    note(self.change_list(node, &list, &change, done).await);
                }
                let done = |held: &UserShardState| held.moderation.is_hidden(&id);
                note(
                    self.change_profile(node, post.head.author, &change, done)
                        .await,
                );
            }
            Signed::Ban(record) => {
                let member = record.author;
                let change = DeltaPayload::Ban(record);
                let all = self.everything(node, member).await?;
                for (thread, _) in &all.threads {
                    let done = |held: &ThreadShardState| held.moderation.is_banned(&member);
                    note(self.change_thread(node, *thread, &change, done).await);
                }
                for (list, _) in &all.lists {
                    let done = |held: &IndexState| held.moderation.is_banned(&member);
                    note(self.change_list(node, list, &change, done).await);
                }
                let done = |held: &UserShardState| held.moderation.is_banned(&member);
                note(self.change_profile(node, member, &change, done).await);
            }
            Signed::Close(thread, record) => {
                let done = |held: &ThreadShardState| held.closed.as_ref() == Some(&record);
                let change = DeltaPayload::CloseThread(record.clone());
                note(self.change_thread(node, thread, &change, done).await);
            }
            Signed::Page(page) => note(self.publish(node, &page).await),
        }
        match failures[..] {
            [] => Ok(()),
            _ => Err(failures.join("\n")),
        }
    }

    async fn publish(&self, node: &mut Node, page: &Page) -> Result<(), String> {
        let new = self.website();
        let address = *new.key().id();
        node.put(new, page.contents()).await?;
        if node.contents(&[address]).await? != [Some(page.contents())] {
            return Err("Freenet holds another version of the webUI".into());
        }
        write(&self.path.join("address"), address.to_string())?;
        println!("done: http://{}/v1/contract/web/{address}/", self.node);
        Ok(())
    }
}

struct Everything {
    lists: Vec<(List, IndexState)>,
    threads: Vec<(Id, ThreadShardState)>,
}

fn link(list: &List) -> Route {
    let list = list.clone();
    Route::List { list, page: 1 }
}

/// The months of these threads that are not in the lists. Authors choose their dates, so a thread
/// can be in a month that has not come yet.
fn other_months(lists: &[(List, IndexState)], first: impl Iterator<Item = Note>) -> HashSet<List> {
    let months = first.filter(Note::is_op).flat_map(|n| lists_with(&n, &[]));
    months
        .filter(|month| lists.iter().all(|(list, _)| list != month))
        .collect()
}

/// The contents of a box after a change.
fn settled<C: Contents>(held: &C, change: &DeltaPayload, settings: &C::Settings) -> C {
    let mut after = held.clone();
    after.add(C::from_change(change.clone()).expect("this box takes such a change"));
    after.settle(settings);
    after
}

fn start(args: [&str; 7]) -> Result<(), String> {
    let [folder, node, public, contracts, name, motto, tag] = args;
    let path = PathBuf::from(folder);
    let public = Public::read(Path::new(public))?;
    // The date is part of every address, and the archive has a page for each month since then.
    let since = public.issuer.since().ok_or("public.json has no date")?;
    let date = day(since).ok_or("public.json has no date")?;
    if since > now() + 86400 {
        return Err(format!(
            "the keys are from the future: {date}. One clock is wrong"
        ));
    }
    if path.join("board.json").exists() {
        return Err(format!("{folder} already has a board"));
    }
    fs::create_dir_all(path.join("contracts")).map_err(|e| format!("{folder}: {e}"))?;
    let mut hashes = vec![];
    for program in PROGRAMS {
        let file = Path::new(program).with_extension("wasm");
        let code = bytes(&Path::new(contracts).join(&file))?;
        write(&path.join("contracts").join(file), &code)?;
        hashes.push(ContractCode::from(code).hash_str());
    }
    let [index_code, thread_code, profile_code] = hashes.try_into().expect("one of each");
    let board = Board {
        name: name.into(),
        motto: motto.into(),
        tag: tag.into(),
        admin: public.admin,
        issuer: public.issuer.clone(),
        index_code,
        thread_code,
        profile_code,
    };
    let json = |r: serde_json::Result<String>| r.map_err(|e| e.to_string());
    write(
        &path.join("board.json"),
        json(serde_json::to_string(&board))?,
    )?;
    write(
        &path.join("public.json"),
        json(serde_json::to_string(&public))?,
    )?;
    write(&path.join("node"), node)?;
    let address = *Folder::open(folder)?.website().key().id();
    println!("made {folder}. Nothing is on Freenet yet. The webUI will be at");
    println!("  http://{node}/v1/contract/web/{address}/");
    println!("The board begins on {date}. For a new board that must be the day when you made its");
    println!("keys. If it is not, set the clock there, make new keys and start again.");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    end(run().await)
}

async fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["start", a, b, c, d, e, f, g] => start([a, b, c, d, e, f, g]),
        ["tags", folder, ref tags @ ..] if !tags.is_empty() => {
            let folder = Folder::open(folder)?;
            let mut node = folder.connect().await?;
            let old = folder.front(&mut node).await?;
            if old.is_none() {
                println!("Freenet cannot find this board. That is right only for a new one.\n");
            }
            let new = tags.iter().map(|t| t.to_string()).collect();
            let old = old.and_then(|front| front.tags);
            folder.ask("tags", Action::Tags { old, new })
        }
        ["hide", folder, link, reason] => {
            let folder = Folder::open(folder)?;
            let (_, post) = folder.find(&mut folder.connect().await?, link).await?;
            let reason = reason.into();
            folder.ask("hide", Action::Hide { post, reason })
        }
        ["ban", folder, link, reason] => {
            let folder = Folder::open(folder)?;
            let mut node = folder.connect().await?;
            let (_, post) = folder.find(&mut node, link).await?;
            let all = folder.everything(&mut node, post.head.author).await?;
            let (lost, unlisted) = folder.lost(&all, post.head.author);
            let reason = reason.into();
            let ban = Action::Ban {
                post,
                reason,
                lost,
                unlisted,
            };
            folder.ask("ban", ban)
        }
        ["close", folder, link] => {
            let folder = Folder::open(folder)?;
            let (held, _) = folder.find(&mut folder.connect().await?, link).await?;
            let held = held.ok_or("Freenet cannot find this thread")?;
            let first = held.op.as_ref().ok_or("this thread has no first post")?;
            let mut kept: Vec<Note> = held.replies.values().map(PostV2::note).collect();
            kept.sort_by_key(|n| n.head.timestamp);
            let first = first.note();
            folder.ask("close", Action::Close { first, kept })
        }
        ["page", folder] => {
            let folder = Folder::open(folder)?;
            let page = bytes(&folder.path.join("page.tar.xz"))?;
            folder.ask("page", Action::Page(page))
        }
        ["send", folder, ref files @ ..] if !files.is_empty() => {
            let folder = Folder::open(folder)?;
            let mut failed = false;
            for file in files {
                let sent = folder.send_file(Path::new(file)).await;
                failed |= sent.is_err();
                if let Err(why) = sent {
                    eprintln!("{file}: {why}");
                }
            }
            match failed {
                true => {
                    Err("NOT FINISHED. If Freenet was the reason, send the same file again.".into())
                }
                false => Ok(()),
            }
        }
        _ => Err(USAGE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freechan_client::Month;
    use freechan_tools::{public, testing::*};

    #[test]
    fn a_ban_reaches_months_that_have_not_come_yet() {
        let one = member(1);
        let month = |month| List::Archive(Month::read(month).unwrap());
        let now = first_post(&one, "now", 1_798_000_000, &["books"]).note();
        let later = first_post(&one, "later", 1_860_000_000, &["books"]).note();
        let answer = reply(&one, now.post_id(), "answer", 1_900_000_000).note();
        let lists = [List::Front, month("2026-12")].map(|list| (list, IndexState::default()));
        let others = other_months(&lists, [now, later, answer].into_iter());
        assert_eq!(others, [month("2028-12")].into());
    }

    #[test]
    fn a_member_can_be_banned_after_the_one_they_answered() {
        let (one, two) = (member(1), member(2));
        let board = board();
        let folder = Folder {
            path: PathBuf::new(),
            public: Public {
                admin: board.admin,
                issuer: board.issuer.clone(),
                page: public(&key(9)),
            },
            board,
            node: String::new(),
        };
        let first = first_post(&one, "first", 1, &["books"]).note();
        let answer = reply(&two, first.post_id(), "answer", 2).note();
        let mut front = IndexState {
            notes: [&first, &answer].map(|n| (n.post_id(), n.clone())).into(),
            ..Default::default()
        };
        front.moderation = Moderation::from_ban(ban(&admin(), one.id(), 3, ""));
        let all = Everything {
            lists: vec![(List::Front, front)],
            threads: vec![],
        };
        let (lost, unlisted) = folder.lost(&all, two.id());
        assert_eq!(
            (&lost[..], &unlisted[..]),
            (&[answer.clone()][..], &[first][..])
        );
        let action = Action::Ban {
            post: answer,
            reason: "a test".into(),
            lost,
            unlisted,
        };
        let admin = folder.board.admin;
        Request { admin, action }.check(&folder.public).unwrap();
    }
}
