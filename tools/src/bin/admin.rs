//! Runs a board, without its keys. It writes requests for the computer that has them, and sends
//! what comes back.

use freechan_client::{deliver, lists_with, read, Board, Id, List, Node, Route};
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
use std::collections::{BTreeMap, BTreeSet};
use std::{fs, path::Path, path::PathBuf, process::ExitCode};

const USAGE: &str = "usage:
  admin start <folder> <node> <public.json> <contracts> <name> <motto> <short name>
      writes the settings of a new board. <node> is like 127.0.0.1:7509, and <contracts> is the
      folder with the built contracts
  admin tags <folder> <tag>...               all tags of the board, not only the new ones
  admin hide <folder> <link> <reason>        hides a post
  admin ban <folder> <link> <reason>         bans the author of a post
  admin close <folder> <link>                closes a thread, and keeps the replies it has now
  admin page <folder>                        a new webUI, from page.tar.xz in the folder
  admin send <folder> <signed request>       can be repeated";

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
        let file = self.path.join(format!("{name}.request"));
        write(&file, pack(&request))?;
        println!("{}", request.describe());
        println!("Nothing has changed yet. Take this to the computer with the keys:");
        println!("  {}", file.display());
        Ok(())
    }

    async fn front(&self, node: &mut Node) -> Result<Option<IndexState>, String> {
        node.read(self.board.list(&List::Front).id()).await
    }

    /// The thread and the post that a link leads to.
    async fn find(&self, node: &mut Node, link: &str) -> Result<(ThreadShardState, Note), String> {
        let link = link.split_once('#').map_or(link, |(_, link)| link);
        let Some(Route::Thread { thread, post }) = Route::parse(link) else {
            return Err("this is not the link of a post".into());
        };
        let held: Option<ThreadShardState> = node.read(self.board.thread(thread).id()).await?;
        let held = held.ok_or("Freenet cannot find this thread")?;
        let start = post.map_or(thread.to_vec(), |post| post.to_vec());
        let mut posts = held.op.iter().chain(held.replies.values());
        let post = posts.find(|p| p.post_id().starts_with(&start));
        let note = post.ok_or("this post is not in its thread")?.note();
        Ok((held, note))
    }

    /// Every list of the board that Freenet has, and every thread that the lists or this member's
    /// profile name.
    async fn everything(&self, node: &mut Node, member: Id) -> Result<Everything, String> {
        let front = self.front(node).await?;
        let front = front.ok_or("Freenet cannot find the front page")?;
        let tags = tags_of(&front).into_iter().map(List::Tag);
        let months = self.board.months(now()).into_iter().map(List::Archive);
        let others: Vec<List> = tags.chain(months).collect();
        let addresses: Vec<_> = others.iter().map(|l| *self.board.list(l).id()).collect();
        let found = node.read_all::<IndexState>(&addresses).await?;
        let mut lists = vec![(List::Front, front)];
        lists.extend(
            others
                .into_iter()
                .zip(found)
                .map(|(list, held)| (list, held.unwrap_or_default())),
        );

        let profile = self.board.profile(member);
        let profile: Option<UserShardState> = node.read(profile.id()).await?;
        let notes = lists.iter().flat_map(|(_, held)| held.notes.values());
        let notes = notes.chain(profile.iter().flat_map(|p| p.notes.values()));
        let ids: BTreeSet<Id> = notes.map(Note::thread_id).collect();
        let addresses: Vec<_> = ids.iter().map(|id| *self.board.thread(*id).id()).collect();
        let found = node.read_all(&addresses).await?;
        let (mut threads, mut missing) = (vec![], vec![]);
        for (id, held) in ids.into_iter().zip(found) {
            match held {
                Some(held) => threads.push((id, held)),
                None => missing.push(id),
            }
        }
        Ok(Everything {
            lists,
            threads,
            missing,
        })
    }

    /// What a ban deletes, worked out with the rules of the contracts.
    fn lost(&self, all: &Everything, member: Id) -> Vec<Note> {
        // Only for this. It is not signed with the key of the admin.
        let ban = DeltaPayload::Ban(ban(&new_key(), member, 0, ""));
        let mut lost: BTreeMap<Id, Note> = BTreeMap::new();
        for (list, held) in &all.lists {
            let after = settled(held, &ban, &self.board.index_params(list.page()));
            let gone = held.notes.iter();
            let gone = gone.filter(|(id, _)| !after.notes.contains_key(*id));
            lost.extend(gone.map(|(id, note)| (*id, note.clone())));
        }
        for (id, held) in &all.threads {
            let after = settled(held, &ban, &self.board.thread_params(*id));
            let gone = held.replies.iter();
            let gone = gone.filter(|(id, _)| !after.replies.contains_key(*id));
            lost.extend(gone.map(|(id, post)| (*id, post.note())));
        }
        let mut lost: Vec<Note> = lost.into_values().collect();
        lost.sort_by_key(|n| n.head.timestamp);
        lost
    }

    /// Adds a change to a list, and checks that it is there.
    async fn change_list(
        &self,
        node: &mut Node,
        list: &List,
        change: &DeltaPayload,
        done: impl Fn(&IndexState) -> bool,
    ) -> Result<(), String> {
        let name = Route::List {
            list: list.clone(),
            page: 1,
        };
        let (address, settings) = (self.board.list(list), self.board.index_params(list.page()));
        let code = async |program| self.code(program);
        let contents = IndexState::from_change(change.clone())?;
        let sent = deliver(node, &code, "index", address, &settings, &contents).await;
        self.confirm(node, &name.to_string(), sent, address.id(), done)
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
            return Err(failed("the change did not arrive".into()));
        }
        println!("done: {name}");
        Ok(())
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
                let thread = post.thread_id();
                let held: Option<ThreadShardState> =
                    node.read(self.board.thread(thread).id()).await?;
                let first = held.and_then(|held| held.op);
                let first = first.ok_or("Freenet cannot find this thread")?.note();
                let mut threads: BTreeSet<Id> =
                    post.head.post_refs.iter().map(|r| r.thread_id).collect();
                threads.remove(&thread);
                let done = |held: &ThreadShardState| held.moderation.is_hidden(&id);
                note(self.change_thread(node, thread, &change, done).await);
                for thread in threads {
                    // It may hold a quote, but anyone can quote a thread that is not there.
                    let _ = self.change_thread(node, thread, &change, done).await;
                }
                let front = self.front(node).await?.unwrap_or_default();
                for list in lists_with(&first, &tags_of(&front)) {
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
                for (list, _) in &all.lists {
                    let done = |held: &IndexState| held.moderation.is_banned(&member);
                    note(self.change_list(node, list, &change, done).await);
                }
                for (thread, _) in &all.threads {
                    let done = |held: &ThreadShardState| held.moderation.is_banned(&member);
                    note(self.change_thread(node, *thread, &change, done).await);
                }
                let done = |held: &UserShardState| held.moderation.is_banned(&member);
                note(self.change_profile(node, member, &change, done).await);
                for thread in all.missing {
                    let link = Route::Thread { thread, post: None };
                    note(Err(format!("{link}: Freenet cannot find this thread")));
                }
            }
            Signed::Close(thread, record) => {
                let done = |held: &ThreadShardState| held.closed.as_ref() == Some(&record);
                let change = DeltaPayload::CloseThread(record.clone());
                note(self.change_thread(node, thread, &change, done).await);
            }
            Signed::Page(page) => note(self.publish(node, &page).await),
        }
        if failures.is_empty() {
            return Ok(());
        }
        Err(format!(
            "NOT FINISHED. Send the same file again.\n{}",
            failures.join("\n")
        ))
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
    missing: Vec<Id>,
}

fn tags_of(front: &IndexState) -> Vec<String> {
    let tags = front.tags.iter().flat_map(|list| &list.tags);
    tags.cloned().collect()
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
            if !all.missing.is_empty() {
                let missing = all.missing.len();
                println!("Freenet cannot find {missing} threads, so the list may be too short.\n");
            }
            let lost = folder.lost(&all, post.head.author);
            let reason = reason.into();
            folder.ask("ban", Action::Ban { post, reason, lost })
        }
        ["close", folder, link] => {
            let folder = Folder::open(folder)?;
            let (held, _) = folder.find(&mut folder.connect().await?, link).await?;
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
        ["send", folder, file] => {
            let signed: Signed = read(&bytes(Path::new(file))?)
                .map_err(|_| format!("{file}: this is not a signed request"))?;
            Folder::open(folder)?.send(signed).await
        }
        _ => Err(USAGE.into()),
    }
}
