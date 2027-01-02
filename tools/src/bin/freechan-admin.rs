//! Runs a board. It shows what will happen, asks, lets an agent sign, sends the result to every box
//! that needs it, and reads each again. It never sees a secret key of the board.

use freechan_client::{
    certificate_text, day, deliver, from_hex, gather, hex, lists_with, name, open, public_text,
    read, Board, Contracts, Gathered, List, Member, Node, Place, ProfileBox, ReputationBox, Route,
    ThreadBox,
};
use freechan_common::{ssh::midnight, v2::*, Approval, ByAdmin, Credential, Id, Issuer};
use freechan_index::IndexState;
use freechan_page::{settings, Page};
use freechan_reputation::ReputationState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{
    agent::{public_key, read_public, Agent},
    by_admin, certify, end, new_key, now, public, words, Signs, UNSIGNED,
};
use freenet_stdlib::prelude::{ContractCode, ContractInstanceId, WrappedContract};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::{
    fs, os::unix::fs::OpenOptionsExt, path::Path, path::PathBuf, process::ExitCode, str::FromStr,
};

const USAGE: &str = "usage:
  freechan-admin start <folder> <node> <keys> <contracts> <name> <motto> <short name>
      writes the settings of a new board. <node> is like 127.0.0.1:7509, <keys> is a folder with
      admin.pub, issuer.pub, page.pub and page.number, and <contracts> one with the built
      contracts. page.number is a text file with the number that was found for the address of the
      webUI, or 0 if any address will do
  freechan-admin approve <folder> <issuer.pub>        lets an issuer admit members
  freechan-admin room <folder> [<public link>]        where a bot certifies keys, or without a link nowhere
  freechan-admin certify <folder> <public key>        admits a member, and prints the certificate
  freechan-admin members <folder> <number>            makes whole SkeletonKeys, to hand out
  freechan-admin tags <folder> <tag>...               adds tags to those that the board has
  freechan-admin remove-tag <folder> <tag>            removes one
  freechan-admin hide <folder> <link> <reason> [<member>]
      hides a post. <member> is the link of its author's page, for a post that only this page still shows
  freechan-admin ban <folder> <link> <reason> [<member>]
      bans the author of a post
  freechan-admin ban-issuer <folder> <issuer.pub> <members to keep> <reason>
      after an issuer key was stolen. <members to keep> is a file like those in <folder>/issued
  freechan-admin close <folder> <link>                closes a thread, and keeps the replies it has now
  freechan-admin page <folder>                        a new webUI, from page.tar.xz in the folder
  freechan-admin move <folder> <contracts>            changes to new contracts, with the next webUI
  freechan-admin send <folder> <file>...              sends what was signed before, again

The agent that has the admin key listens at <folder>/admin.agent, and so for issuer and page.";

const KEYS: [&str; 3] = ["admin", "issuer", "page"];
/// The built contracts of the boxes that a move changes.
const PROGRAMS: [&str; 4] = ["index", "thread", "reputation", "profile"];

/// What was signed, and may have to be sent again.
#[derive(Serialize, Deserialize, Clone, Debug)]
enum Signed {
    Tags(TagList),
    Hide(Box<Note>, TombstoneRecordV2),
    Ban(BanRecord),
    Close(CloseRecord),
    /// As the box of the webUI holds it.
    #[serde(with = "serde_bytes")]
    Page(Vec<u8>),
}

/// The folder of a board.
struct Folder {
    path: PathBuf,
    board: Board,
    /// The address of the Freenet node, so that a test board never meets the real network.
    node: String,
}

fn text(file: &Path) -> Result<String, String> {
    fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

/// Never leaves half a file, also when the computer stops.
fn write(file: &Path, contents: impl AsRef<[u8]>) -> Result<(), String> {
    let new = file.with_added_extension("new");
    let written = fs::File::create(&new).and_then(|mut f| {
        f.write_all(contents.as_ref())?;
        f.sync_all()?;
        fs::rename(&new, file)
    });
    written.map_err(|e| format!("{}: {e}", file.display()))
}

fn make(folder: PathBuf) -> Result<PathBuf, String> {
    fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(folder)
}

/// Shows what will happen, and goes on only after a yes.
fn ask(what: &str) -> Result<(), String> {
    print!("{what}\nDo this? Type yes: ");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    let mut answer = String::new();
    let read = std::io::stdin().read_line(&mut answer);
    read.map_err(|e| e.to_string())?;
    match answer.trim() {
        "yes" => Ok(()),
        _ => Err("nothing was done".into()),
    }
}

fn check_reason(reason: &str) -> Result<(), String> {
    match reason.len() {
        1..=MAX_REASON => Ok(()),
        _ => Err(format!("a reason has 1 to {MAX_REASON} bytes")),
    }
}

fn number<N: FromStr>(file: &Path) -> Result<N, String> {
    let number = text(file)?.trim().parse();
    number.map_err(|_| format!("{}: not a number, or too large", file.display()))
}

/// For the next webUI. Freenet keeps the one with the highest version, so this never goes back,
/// even when the clock does.
fn next_version(file: &Path, now: i64) -> Result<u32, String> {
    let last = match file.try_exists() {
        Ok(false) => 0i64,
        _ => number(file)?,
    };
    let next = u32::try_from(now.max(last + 1)).map_err(|_| "the clock is wrong")?;
    write(file, next.to_string())?;
    Ok(next)
}

fn bytes(file: &Path) -> Result<Vec<u8>, String> {
    fs::read(file).map_err(|e| format!("{}: {e}", file.display()))
}

impl Folder {
    fn open(path: &str) -> Result<Self, String> {
        let path = PathBuf::from(path);
        Ok(Self {
            board: Board::from_json(&text(&path.join("board.json"))?)?,
            node: text(&path.join("node"))?.trim().into(),
            path,
        })
    }

    /// Writes the settings that clients read. They get into the webUI with the next one.
    fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string(&self.board).map_err(|e| e.to_string())?;
        write(&self.path.join("board.json"), json)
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
    fn website(&self) -> Result<WrappedContract, String> {
        let key = read_public(&self.path.join("page.pub"))?;
        let settings = settings(&key, number(&self.path.join("page.number"))?);
        Ok(freechan_client::contract(&self.code("page")?, settings))
    }

    /// The public ones of the board.
    fn keys<const N: usize>(&self, names: [&str; N]) -> Result<Vec<Id>, String> {
        let file = |name| self.path.join(name).with_extension("pub");
        let keys = names.iter().map(|name| read_public(&file(name)));
        keys.collect()
    }

    fn agent(&self, name: &str) -> Result<Agent, String> {
        Agent::open(&self.path, name)
    }

    fn by_admin<R: ByAdmin>(&self, record: R) -> Result<R, String> {
        let agent = self.agent("admin")?;
        if agent.key != self.board.admin {
            return Err("admin.pub is not the key of this board".into());
        }
        by_admin(&agent, record)
    }

    fn is_issuer(&self, key: &Id) -> bool {
        self.board.issuers.iter().any(|known| known.key == *key)
    }

    /// The list of those whom this issuer admitted.
    fn issued(&self, issuer: &Id) -> PathBuf {
        let name = hex(&issuer[..8]) + ".pub";
        self.path.join("issued").join(name)
    }

    /// Admits a member. The list of those who were admitted decides who stays when the issuer key
    /// is stolen, so it comes first.
    fn admit(&self, member: &Id) -> Result<Credential, String> {
        let issuer = self.agent("issuer")?;
        let approved = self.board.issuers.iter().find(|i| i.key == issuer.key);
        let approved =
            approved.ok_or("the issuer key is not approved yet: freechan-admin approve")?;
        make(self.path.join("issued"))?;
        let list = self.issued(&issuer.key);
        // The boxes count votes only under the older of two certificates.
        let known = if list.exists() {
            text(&list)?
        } else {
            String::new()
        };
        let mut known = known.lines();
        if let Some(line) = known.find(|line| public_key(line).as_ref() == Ok(member)) {
            let who = line.splitn(3, ' ').last().unwrap_or_default();
            let list = list.display();
            return Err(format!("this key is certified already: {who}, in {list}"));
        }
        let (today, nonce) = (midnight(now()), public(&new_key()));
        let certificate = certify(&issuer, member, today, nonce)?;
        let comment = format!("{} {}", name(member), day(today).unwrap_or_default());
        // Its own line, also when someone edited the file.
        let line = "\n".to_string() + &public_text(member, &comment);
        let mut file = fs::OpenOptions::new();
        let written = file
            .create(true)
            .append(true)
            .open(&list)
            .and_then(|mut f| {
                f.write_all(line.as_bytes())?;
                f.sync_all()
            });
        written.map_err(|e| format!("{}: {e}", list.display()))?;
        Ok(Credential {
            approval: approved.approval.clone(),
            certificate,
        })
    }

    /// Keeps what was signed, to send it again after a failure, and then sends it.
    async fn send_new(&self, name: &str, signed: Signed) -> Result<(), String> {
        let signed = pack(&signed);
        // Two can be signed in the same second.
        let hash = &blake3::hash(&signed).to_hex()[..8];
        let file = make(self.path.join("sent"))?.join(format!("{name}-{}-{hash}", now()));
        write(&file, signed)?;
        self.send_file(&file).await
    }

    /// The newest ban of this key, in any box or in the folder of what was signed.
    fn banned(&self, all: &Everything, key: &Id) -> Result<Option<BanRecord>, String> {
        let lists = all.lists.iter().map(|(_, held)| &held.moderation);
        let threads = all.threads.iter().map(|(_, held)| &held.moderation);
        let bans = lists.chain(threads).filter_map(|held| held.bans.get(key));
        let mut newest = BTreeMap::new();
        let signed = self.signed("ban-", |signed| match signed {
            Signed::Ban(ban) => Some(ban),
            _ => None,
        })?;
        for ban in bans.cloned().chain(signed) {
            keep(&mut newest, ban.key, ban, |b| b.timestamp);
        }
        Ok(newest.remove(key))
    }

    /// Freenet takes the list of tags only as a whole. If it does not find the present one, or gives
    /// an old one, a list made from that would remove tags. So this looks at what was signed too.
    fn newest_tags(&self, found: Option<TagList>) -> Result<Option<TagList>, String> {
        let signed = self.signed("tags-", |signed| match signed {
            Signed::Tags(list) => Some(list),
            _ => None,
        })?;
        let mut newest = found;
        for list in signed {
            replace(&mut newest, Some(list), |list| list.timestamp);
        }
        Ok(newest)
    }

    /// Signs the changed list after the question, and sends it. `nothing` says why there is none.
    async fn change_tags(
        &self,
        change: impl FnOnce(&mut BTreeSet<String>),
        nothing: String,
    ) -> Result<(), String> {
        let front = self.front(&mut self.connect().await?).await?;
        let found = front.and_then(|front| front.tags);
        let newest = self.newest_tags(found.clone())?;
        let mut tags = newest.iter().flat_map(|l| &l.tags).cloned().collect();
        change(&mut tags);
        if found == newest && newest.iter().flat_map(|l| &l.tags).eq(&tags) {
            return Err(nothing);
        }
        ask(&words::tags(found.as_ref(), newest.is_some(), &tags))?;
        let list = self.by_admin(TagList {
            tags,
            timestamp: later(newest.map(|list| list.timestamp), now()),
            signature: UNSIGNED,
        })?;
        self.send_new("tags", Signed::Tags(list)).await
    }

    /// What was signed before, of the kind whose files start like this.
    fn signed<T>(
        &self,
        kind: &str,
        wanted: impl Fn(Signed) -> Option<T>,
    ) -> Result<Vec<T>, String> {
        let folder = self.path.join("sent");
        if !folder.exists() {
            return Ok(vec![]);
        }
        let failed = |e: std::io::Error| format!("{}: {e}", folder.display());
        let mut all = vec![];
        for file in fs::read_dir(&folder).map_err(failed)? {
            let file = file.map_err(failed)?.path();
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            // A file that ends in "new" was never finished.
            if name.starts_with(kind) && !name.ends_with(".new") {
                let signed = read(&bytes(&file)?).ok().and_then(&wanted);
                all.push(signed.ok_or(format!("{}: this file is damaged", file.display()))?);
            }
        }
        Ok(all)
    }

    /// Signs a ban after the question, and sends it. Another may have been signed meanwhile.
    async fn ban(&self, all: &Everything, record: BanRecord) -> Result<(), String> {
        let last = self.banned(all, &record.key)?;
        let record = self.by_admin(BanRecord {
            timestamp: later(last.map(|ban| ban.timestamp), now()),
            ..record
        })?;
        self.send_new("ban", Signed::Ban(record.clone())).await?;
        match self.banned(all, &record.key)? == Some(record) {
            true => Ok(()),
            false => Err("a newer ban of this key counts, and not this one".into()),
        }
    }

    async fn front(&self, node: &mut Node) -> Result<Option<IndexState>, String> {
        let code = async |program| self.code(program);
        open(node, &self.board, &code, &List::Front).await
    }

    async fn thread(&self, node: &mut Node, id: Id) -> Result<Option<ThreadShardState>, String> {
        let code = async |program| self.code(program);
        open(node, &self.board, &code, &ThreadBox(id)).await
    }

    /// What these boxes and, after a move, the older ones hold together. `bans` are those of the front
    /// page. Says whether the new one is there.
    async fn whole<P: Place>(
        &self,
        node: &mut Node,
        places: impl IntoIterator<Item = P>,
        bans: &Moderation,
    ) -> Result<Vec<(Option<P::Held>, bool)>, String> {
        let all = gather(node, &self.board, places).await?.into_iter();
        let whole = |one: Gathered<P>| {
            let held = one.whole(&self.board, bans).map(|(held, _)| held);
            (held, one.is_there())
        };
        Ok(all.map(whole).collect())
    }

    /// Every list of the board. It says which are empty, or not found.
    async fn lists(&self, node: &mut Node) -> Result<Vec<(List, IndexState)>, String> {
        let front = self.front(node).await?;
        let front = front.ok_or("Freenet cannot find the front page")?;
        let tags = front.tags.iter().flat_map(|list| &list.tags);
        let others: Vec<List> = tags.cloned().map(List::Tag).collect();
        let found = self.whole(node, others.iter().cloned(), &front.moderation);
        let found = found.await?.into_iter();
        let found = found.map(|(held, _)| held.unwrap_or_default());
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
    /// sending the post, and then there is only the note. `member` is the link of the author's page, if the
    /// post is only there.
    async fn find(
        &self,
        node: &mut Node,
        link: &str,
        member: &[&str],
    ) -> Result<(Option<ThreadShardState>, Note), String> {
        let route = |link: &str| Route::parse(link.split_once('#').map_or(link, |(_, link)| link));
        let Some(Route::Thread { thread, post }) = route(link) else {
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
        if let Some(note) = self.listed(node, &right).await? {
            return Ok((held, note));
        }
        let Some(link) = member.first() else {
            return Err(
                "Freenet cannot find this post. If the page of its author still shows it, \
                add the link of that page at the end"
                    .into(),
            );
        };
        let Some(Route::Member { member, .. }) = route(link) else {
            return Err("this is not the link of a member's page".into());
        };
        let bans = Moderation::default();
        let found = self.whole(node, [ProfileBox(member)], &bans).await?;
        let own = found
            .into_iter()
            .find_map(|(held, _)| held)
            .unwrap_or_default();
        let note = own.notes.into_values().find(right);
        Ok((held, note.ok_or("this page does not have the post")?))
    }

    /// Every list, and every thread that they or an earlier ban name.
    async fn everything(&self, node: &mut Node) -> Result<Everything, String> {
        let lists = self.lists(node).await?;
        let bans = lists[0].1.moderation.clone();
        let notes = lists.iter().flat_map(|(_, held)| held.notes.values());
        let mut ids: BTreeSet<Id> = notes.map(Note::thread_id).collect();
        // A ban removes notes, and with them the only trace of a thread that it did not reach.
        let file = self.path.join("threads");
        if file.exists() {
            ids.extend(text(&file)?.lines().filter_map(from_hex).map(Id::new));
        }
        let all: String = ids.iter().map(|id| hex(&id[..]) + "\n").collect();
        write(&file, all)?;

        if !self.board.earlier.is_empty() {
            println!("reading {} threads, also from before the move. For each 32 that nobody has opened since, Freenet can take a minute", ids.len());
        }
        let found = self
            .whole(node, ids.iter().copied().map(ThreadBox), &bans)
            .await?;
        let mut threads = vec![];
        let mut unmoved = BTreeSet::new();
        for (thread, (held, there)) in ids.into_iter().zip(found) {
            match held {
                Some(held) => {
                    threads.push((thread, held));
                    if !there {
                        unmoved.insert(thread);
                    }
                }
                None => println!("not found: {}", Route::Thread { thread, post: None }),
            }
        }
        Ok(Everything {
            lists,
            threads,
            unmoved,
        })
    }

    /// The replies that a ban deletes, and the first posts of the threads that leave a list. The
    /// rules of the contracts say which.
    fn lost(&self, all: &Everything, record: &BanRecord) -> (Vec<Note>, Vec<Note>) {
        let out = Moderation::from_ban(record.clone());
        let ban = DeltaPayload::Ban(record.clone());
        let mut gone: BTreeMap<Id, Note> = BTreeMap::new();
        for (_, held) in &all.lists {
            let after = settled(held, &ban);
            let left = held.notes.iter();
            let left = left.filter(|(id, _)| !after.notes.contains_key(*id));
            gone.extend(left.map(|(id, note)| (*id, note.clone())));
        }
        for (_, held) in &all.threads {
            let after = settled(held, &ban);
            let left = held.replies.iter();
            let left = left.filter(|(id, _)| !after.replies.contains_key(*id));
            gone.extend(left.map(|(id, post)| (*id, post.note())));
        }
        let mut gone: Vec<Note> = gone.into_values().collect();
        gone.sort_by_key(|n| n.head.timestamp);
        let (unlisted, mut replies): (Vec<_>, Vec<_>) = gone.into_iter().partition(Note::is_op);
        // Replies by others only leave the list with their thread.
        replies.retain(|n| out.is_banned(&n.head.issuer, &n.head.author));
        (replies, unlisted)
    }

    /// Adds a change to a box, and checks that it is there. `name` is for the messages.
    async fn change<P: Place>(
        &self,
        node: &mut Node,
        name: &str,
        place: &P,
        change: &DeltaPayload,
        done: impl Fn(&P::Held) -> bool,
    ) -> Result<(), String> {
        let code = async |program| self.code(program);
        let contents = P::Held::from_change(change.clone())?;
        let sent = deliver(node, &self.board, &code, place, &contents).await;
        let address = place.address(&self.board);
        self.confirm(node, name, sent, address.id(), done).await
    }

    async fn change_list(
        &self,
        node: &mut Node,
        list: &List,
        change: &DeltaPayload,
        done: impl Fn(&IndexState) -> bool,
    ) -> Result<(), String> {
        let name = link(list).to_string();
        self.change(node, &name, list, change, done).await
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

    async fn send_file(&self, file: &Path) -> Result<(), String> {
        let signed = read(&bytes(file)?).map_err(|_| "this is not a file from the folder sent")?;
        let sent = self.send(signed).await;
        sent.map_err(|why| {
            let (folder, file) = (self.path.display(), file.display());
            format!("{why}\nNOT FINISHED. If Freenet was the reason, run this again:\n  freechan-admin send '{folder}' '{file}'")
        })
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
            }
            Signed::Ban(record) => {
                if !self.board.earlier.is_empty() {
                    // The rest can take long, and pages take the ban from here.
                    let front = self
                        .front(node)
                        .await?
                        .ok_or("Freenet cannot find the front page")?;
                    let front = Everything {
                        lists: vec![(List::Front, front)],
                        threads: vec![],
                        unmoved: BTreeSet::new(),
                    };
                    let newest = self.banned(&front, &record.key)?;
                    if !newest.is_some_and(|ban| replaces(&ban, &record, |b| b.timestamp)) {
                        let change = DeltaPayload::Ban(record.clone());
                        let done = |held: &IndexState| arrived(&held.moderation, &record);
                        note(self.change_list(node, &List::Front, &change, done).await);
                    }
                }
                let all = self.everything(node).await?;
                // An older ban may keep fewer members, and what it deletes does not come back.
                let newest = self.banned(&all, &record.key)?;
                let newest = newest.filter(|ban| replaces(ban, &record, |b| b.timestamp));
                if newest.is_some() {
                    println!("a newer ban of this key counts, so that one is sent");
                }
                let record = newest.unwrap_or(record);
                let change = DeltaPayload::Ban(record.clone());
                if !all.unmoved.is_empty() {
                    println!(
                        "{} threads were not opened since the move. The ban reaches them when they are",
                        all.unmoved.len()
                    );
                }
                let there = |(thread, _): &&(Id, _)| !all.unmoved.contains(thread);
                for (thread, _) in all.threads.iter().filter(there) {
                    let done = |held: &ThreadShardState| arrived(&held.moderation, &record);
                    note(self.change_thread(node, *thread, &change, done).await);
                }
                for (list, _) in &all.lists {
                    let done = |held: &IndexState| arrived(&held.moderation, &record);
                    note(self.change_list(node, list, &change, done).await);
                }
                if ReputationBox.exists(&self.board) {
                    let done = |held: &ReputationState| arrived(&held.moderation, &record);
                    let name = "the reputation box";
                    note(self.change(node, name, &ReputationBox, &change, done).await);
                }
            }
            Signed::Close(record) => {
                let thread = record.thread_id;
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

    async fn publish(&self, node: &mut Node, page: &[u8]) -> Result<(), String> {
        let new = self.website()?;
        let address = *new.key().id();
        node.put(new, page.to_vec()).await?;
        if node.contents(&[address]).await? != [Some(page.to_vec())] {
            return Err("Freenet holds another version of the webUI".into());
        }
        write(&self.path.join("address"), address.to_string())?;
        println!("done: http://{}/v1/contract/web/{address}/", self.node);
        Ok(())
    }
}

fn arrived(held: &Moderation, ban: &BanRecord) -> bool {
    held.bans.get(&ban.key) == Some(ban)
}

struct Everything {
    lists: Vec<(List, IndexState)>,
    threads: Vec<(Id, ThreadShardState)>,
    /// Threads that are still only in an older box.
    unmoved: BTreeSet<Id>,
}

fn link(list: &List) -> Route {
    let list = list.clone();
    Route::List { list, page: 1 }
}

/// The contents of a box after a change.
fn settled<C: Contents>(held: &C, change: &DeltaPayload) -> C {
    let mut after = held.clone();
    after.add(C::from_change(change.clone()).expect("this box takes such a change"));
    after.settle();
    after
}

fn contracts_in(folder: &Path) -> Result<Contracts, String> {
    let hash = |program: &str| {
        let code = bytes(&folder.join(program).with_extension("wasm"))?;
        Ok::<_, String>(ContractCode::from(code).hash_str())
    };
    Ok(Contracts {
        index: hash("index")?,
        thread: hash("thread")?,
        reputation: Some(hash("reputation")?),
        profile: Some(hash("profile")?),
    })
}

fn copy_contracts(from: &Path, board: &Path) -> Result<(), String> {
    for program in PROGRAMS {
        let file = Path::new(program).with_extension("wasm");
        write(
            &board.join("contracts").join(&file),
            bytes(&from.join(&file))?,
        )?;
    }
    Ok(())
}

/// The new contracts take the place of the present ones, which clients then know as earlier ones.
fn moved(board: &Board, new: Contracts) -> Result<Board, String> {
    if new == board.contracts {
        return Err("the board has these contracts already".into());
    }
    let mut earlier = vec![board.contracts.clone()];
    earlier.extend(board.earlier.iter().cloned());
    // A move back.
    earlier.retain(|contracts| *contracts != new);
    Ok(Board {
        contracts: new,
        earlier,
        ..board.clone()
    })
}

/// Not an invitation, which is a secret.
fn is_room(link: &str) -> bool {
    let after = link.strip_prefix("https://freenet.org/open#");
    let parts = after.and_then(|after| after.split_once("/?room="));
    let word = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric());
    parts.is_some_and(|(river, room)| word(river) && word(room))
}

fn start(args: [&str; 7]) -> Result<(), String> {
    let [folder, node, keys, contracts, name, motto, tag] = args;
    let path = PathBuf::from(folder);
    if path.join("board.json").exists() {
        return Err(format!("{folder} already has a board"));
    }
    let beside_key: u64 = number(&Path::new(keys).join("page.number"))?;
    make(path.join("contracts"))?;
    write(&path.join("page.number"), beside_key.to_string())?;
    let mut public = vec![];
    for name in KEYS {
        let file = Path::new(name).with_extension("pub");
        let key = read_public(&Path::new(keys).join(&file))?;
        if public.contains(&key) {
            return Err("the three keys must be different".into());
        }
        write(&path.join(file), public_text(&key, name))?;
        public.push(key);
    }
    let from = Path::new(contracts);
    let contracts = contracts_in(from)?;
    copy_contracts(from, &path)?;
    let page = Path::new("contracts/page.wasm");
    write(&path.join(page), bytes(&from.join("page.wasm"))?)?;
    let folder = Folder {
        board: Board {
            name: name.into(),
            motto: motto.into(),
            tag: tag.into(),
            admin: public[0],
            issuers: vec![],
            room: None,
            contracts,
            earlier: vec![],
        },
        node: node.into(),
        path,
    };
    write(&folder.path.join("node"), node)?;
    folder.save()?;
    let (path, address) = (folder.path.display(), *folder.website()?.key().id());
    println!("made {path}. Nothing is on Freenet yet. The webUI will be at");
    println!("  http://{node}/v1/contract/web/{address}/");
    println!(
        "The board begins today, {}.",
        day(now()).unwrap_or_default()
    );
    println!("Next: freechan-admin approve {path} {path}/issuer.pub");
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    end(run().await)
}

async fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let unsigned = |key, keep, reason: &str| BanRecord {
        key,
        keep,
        timestamp: now(),
        reason: reason.into(),
        signature: UNSIGNED,
    };
    match args[..] {
        ["start", a, b, c, d, e, f, g] => start([a, b, c, d, e, f, g]),
        ["approve", folder, issuer] => {
            let (path, folder) = (folder, Folder::open(folder)?);
            let key = read_public(Path::new(issuer))?;
            if folder.keys(["admin", "page"])?.contains(&key) {
                return Err(
                    "this is the key of the admin or of the webUI, not of an issuer".into(),
                );
            }
            let unknown = |folder: &Folder| match folder.is_issuer(&key) {
                true => Err("this issuer is approved already"),
                false => Ok(()),
            };
            unknown(&folder)?;
            ask(&words::approve(&key))?;
            let approval = Approval {
                since: midnight(now()),
                signature: UNSIGNED,
            };
            let approved = folder.by_admin(Issuer { key, approval })?;
            // It may have changed while the question was open.
            let mut folder = Folder::open(path)?;
            unknown(&folder)?;
            folder.board.issuers.push(approved);
            folder.save()?;
            println!("approved. Members of this issuer can log in with the next webUI:");
            println!("  tools/build.sh page, and then freechan-admin page");
            Ok(())
        }
        ["room", folder, ref link @ ..] if link.len() < 2 => {
            let mut folder = Folder::open(folder)?;
            if link.iter().any(|link| !is_room(link)) {
                return Err(
                    "this is not the public link of a room. River shows it in \"Room details\", \
                    and it is like https://freenet.org/open#raAq.../?room=DBrn..."
                        .into(),
                );
            }
            folder.board.room = link.first().map(|link| link.to_string());
            folder.save()?;
            match &folder.board.room {
                Some(room) => println!(
                    "saved {room}\nwith the next webUI, \"New ID\" opens this room on the reader's own node"
                ),
                None => println!("with the next webUI, \"New ID\" leads to the admin"),
            }
            Ok(())
        }
        ["certify", folder, key] => {
            let (folder, member) = (Folder::open(folder)?, public_key(key)?);
            let issuer = folder.agent("issuer")?.key;
            if folder.keys(KEYS)?.contains(&member) || folder.is_issuer(&member) {
                return Err("this is a key of the board, not of a member".into());
            }
            let credential = folder.admit(&member)?;
            print!(
                "{}",
                certificate_text(&credential.certificate, &issuer, &member)
            );
            Ok(())
        }
        ["members", folder, number] => {
            let folder = Folder::open(folder)?;
            let number: usize = number.parse().map_err(|_| USAGE)?;
            let keys = make(folder.path.join("skeletonkeys"))?;
            for _ in 0..number {
                let key = new_key();
                let member = Member {
                    credential: folder.admit(&public(&key))?,
                    issuer: folder.agent("issuer")?.key,
                    board: folder.board.admin,
                    key,
                };
                let file = keys.join(name(&member.id()) + ".skeletonkey");
                // Only its owner can read it, and it never replaces another.
                let mut new = fs::OpenOptions::new();
                let new = new.write(true).create_new(true).mode(0o600).open(&file);
                let written = new.and_then(|mut f| f.write_all(member.export().as_bytes()));
                written.map_err(|e| format!("{}: {e}", file.display()))?;
                println!("{}", file.display());
            }
            Ok(())
        }
        ["tags", folder, ref tags @ ..] if !tags.is_empty() => {
            let folder = Folder::open(folder)?;
            let new: BTreeSet<String> = tags.iter().map(|t| t.to_string()).collect();
            if let Some(wrong) = new.iter().find(|tag| !valid_tag(tag)) {
                return Err(format!(
                    "\"{wrong}\" is not allowed: a tag has 1 to {MAX_TAG_LEN} of a to z, 0 to 9 and -"
                ));
            }
            let nothing = "the board has these tags already".into();
            folder.change_tags(|all| all.extend(new), nothing).await
        }
        ["remove-tag", folder, tag] => {
            let nothing = format!("the board has no tag \"{tag}\"");
            let folder = Folder::open(folder)?;
            folder
                .change_tags(|all| all.retain(|t| t != tag), nothing)
                .await
        }
        ["hide", folder, link, reason, ref member @ ..] if member.len() < 2 => {
            let folder = Folder::open(folder)?;
            check_reason(reason)?;
            let (_, post) = folder
                .find(&mut folder.connect().await?, link, member)
                .await?;
            ask(&words::hide(&post, reason))?;
            let record = folder.by_admin(TombstoneRecordV2 {
                post_id: post.post_id(),
                timestamp: now(),
                reason: reason.into(),
                signature: UNSIGNED,
            })?;
            folder
                .send_new("hide", Signed::Hide(post.into(), record))
                .await
        }
        ["ban", folder, link, reason, ref member @ ..] if member.len() < 2 => {
            let folder = Folder::open(folder)?;
            check_reason(reason)?;
            let mut node = folder.connect().await?;
            let (_, post) = folder.find(&mut node, link, member).await?;
            let member = post.head.author;
            // Whoever stole it can make it a member. Without a list, everyone it admitted would go.
            if folder.is_issuer(&member) {
                return Err("the author has the key of an issuer, so it was stolen. \
                    Use ban-issuer, which keeps the honest members"
                    .into());
            }
            let all = folder.everything(&mut node).await?;
            let record = unsigned(member, BTreeSet::new(), reason);
            let (lost, unlisted) = folder.lost(&all, &record);
            ask(&words::ban(&post, reason, &lost, &unlisted))?;
            folder.ban(&all, record).await
        }
        ["ban-issuer", folder, issuer, keep, reason] => {
            let folder = Folder::open(folder)?;
            check_reason(reason)?;
            let key = read_public(Path::new(issuer))?;
            if !folder.is_issuer(&key) {
                return Err("this board never approved this issuer".into());
            }
            let list = text(Path::new(keep))?;
            let keep = members(&list).map_err(|why| format!("{keep}, {why}"))?;
            // The wrong list would ban honest members.
            let file = folder.issued(&key);
            let admitted = match file.exists() {
                true => Some(
                    members(&text(&file)?).map_err(|why| format!("{}, {why}", file.display()))?,
                ),
                false => None,
            };
            let all = folder.everything(&mut folder.connect().await?).await?;
            let record = unsigned(key, keep, reason);
            let (lost, unlisted) = folder.lost(&all, &record);
            ask(&words::ban_issuer(
                &record,
                admitted.as_ref(),
                &lost,
                &unlisted,
            ))?;
            folder.ban(&all, record).await
        }
        ["close", folder, link] => {
            let folder = Folder::open(folder)?;
            let (held, _) = folder.find(&mut folder.connect().await?, link, &[]).await?;
            let held = held.ok_or("Freenet cannot find this thread")?;
            let first = held.op.as_ref().ok_or("this thread has no first post")?;
            let mut kept: Vec<Note> = held.replies.values().map(PostV2::note).collect();
            kept.sort_by_key(|n| n.head.timestamp);
            ask(&words::close(&first.note(), &kept))?;
            let record = folder.by_admin(CloseRecord {
                thread_id: first.post_id(),
                kept: kept.iter().map(Note::post_id).collect(),
                timestamp: later(held.closed.as_ref().map(|old| old.timestamp), now()),
                signature: UNSIGNED,
            })?;
            folder.send_new("close", Signed::Close(record)).await
        }
        ["page", folder] => {
            let folder = Folder::open(folder)?;
            let archive = bytes(&folder.path.join("page.tar.xz"))?;
            ask(&words::page(folder.website()?.key().id(), &archive))?;
            let version = next_version(&folder.path.join("page.version"), now())?;
            let agent = folder.agent("page")?;
            let page = Page::sign(version, archive, |bytes| agent.sign_bytes(bytes))?;
            folder.send_new("page", Signed::Page(page.to_bytes())).await
        }
        ["move", path, contracts] => {
            let from = Path::new(contracts);
            let board = moved(&Folder::open(path)?.board, contracts_in(from)?)?;
            ask(&words::moved(&board))?;
            // It may have changed while the question was open.
            let mut folder = Folder::open(path)?;
            folder.board = moved(&folder.board, contracts_in(from)?)?;
            // Never the one of the webUI: that would change its address.
            copy_contracts(from, &folder.path)?;
            folder.save()?;
            println!("done, and nothing is on Freenet yet. Next:");
            println!("  1. tools/build.sh page {path}");
            println!("  2. freechan-admin page {path}");
            Ok(())
        }
        ["send", folder, ref files @ ..] if !files.is_empty() => {
            let folder = Folder::open(folder)?;
            let mut failed = false;
            for file in files {
                println!("{file}");
                if let Err(why) = folder.send_file(Path::new(file)).await {
                    failed = true;
                    eprintln!("{why}");
                }
            }
            match failed {
                true => Err("NOT FINISHED: see above.".into()),
                false => Ok(()),
            }
        }
        _ => Err(USAGE.into()),
    }
}

/// The newest record counts, whatever this computer thinks that the time is.
fn later(old: Option<i64>, now: i64) -> i64 {
    old.map_or(now, |old| now.max(old.saturating_add(1)))
}

/// Reads a list of public keys, one on each line.
fn members(list: &str) -> Result<BTreeSet<Id>, String> {
    let lines = list.lines().zip(1..);
    let lines = lines.filter(|(line, _)| !line.trim().is_empty());
    let read = |(line, i)| public_key(line).map_err(|why| format!("line {i}: {why}"));
    lines.map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use freechan_tools::{ban, ban_issuer, tag_list, testing::*};

    /// Nothing here connects, and there is no agent.
    fn folder() -> Folder {
        Folder {
            path: PathBuf::new(),
            board: board(),
            node: String::new(),
        }
    }

    #[test]
    fn a_member_can_be_banned_after_the_one_they_answered() {
        let (one, two) = (member(1), member(2));
        let first = first_post(&one, "first", 1, &["books"]).note();
        let answer = reply(&two, first.post_id(), "answer", 2).note();
        let mut front = IndexState {
            notes: [&first, &answer].map(|n| (n.post_id(), n.clone())).into(),
            ..Default::default()
        };
        front.moderation = Moderation::from_ban(ban(&admin(), one.id(), 3, ""));
        let all = Everything {
            unmoved: BTreeSet::new(),
            lists: vec![(List::Front, front)],
            threads: vec![],
        };
        let lost = folder().lost(&all, &ban(&admin(), two.id(), 4, ""));
        assert_eq!(lost, (vec![answer], vec![first]));
    }

    #[test]
    fn a_banned_issuer_loses_only_who_is_not_in_the_list() {
        let stolen = key(77);
        let [kept, thief] = [11, 12].map(|seed| member_of(&stolen, seed));
        let first = first_post(&member(1), "first", 1, &["books"]).note();
        let notes = [
            reply(&kept, first.post_id(), "kept", 2).note(),
            reply(&thief, first.post_id(), "lost", 3).note(),
            first_post(&thief, "lost too", 4, &["books"]).note(),
            first,
        ];
        let front = IndexState {
            notes: notes.each_ref().map(|n| (n.post_id(), n.clone())).into(),
            ..Default::default()
        };
        let all = Everything {
            unmoved: BTreeSet::new(),
            lists: vec![(List::Front, front)],
            threads: vec![],
        };
        let ban = ban_issuer(&admin(), public(&stolen), &[kept.id()], 5, "");
        let [_, lost, unlisted, _] = notes;
        assert_eq!(folder().lost(&all, &ban), (vec![lost], vec![unlisted]));
    }

    #[test]
    fn a_move_keeps_the_earlier_contracts_once_and_the_newest_first() {
        let named = |name: &str| Contracts {
            index: name.into(),
            ..board().contracts
        };
        let first = Board {
            contracts: named("one"),
            room: Some("a room".into()),
            ..board()
        };
        assert!(moved(&first, named("one")).is_err());
        let third = moved(&moved(&first, named("two")).unwrap(), named("three")).unwrap();
        assert_eq!(third.contracts, named("three"));
        assert_eq!(third.earlier, [named("two"), named("one")]);
        assert_eq!((&third.admin, &third.tag), (&first.admin, &first.tag));
        assert_eq!(third.room, first.room);
        let back = moved(&third, named("one")).unwrap();
        assert_eq!(back.contracts, named("one"));
        assert_eq!(back.earlier, [named("three"), named("two")]);
    }

    #[test]
    fn only_a_public_link_of_a_room_is_taken() {
        let link = "https://freenet.org/open#raAq/?room=DBrn";
        assert!(is_room(link));
        for wrong in [
            "",
            "DBrn",
            "https://freenet.org/open#raAq/",
            "https://freenet.org/open#raAq/?room=",
            // This one is a secret, and lets in only one.
            "https://freenet.org/open#raAq/?invitation=DBrn",
            "https://freenet.org/open#raAq/?room=DBrn&invitation=DBrn",
            "https://example.org/open#raAq/?room=DBrn",
            "javascript:alert(1)//?room=DBrn",
        ] {
            assert!(!is_room(wrong), "{wrong}");
        }
    }

    fn folder_on_disk(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("freechan-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Folder { path, ..folder() }
    }

    #[test]
    fn the_newest_list_of_tags_counts_wherever_it_is() {
        let folder = folder_on_disk("tags");
        let list = |day, tags: &[&str]| Some(tag_list(&admin(), day, tags));
        let (old, new) = (list(1, &["books"]), list(2, &["books", "craft"]));
        assert_eq!(folder.newest_tags(None), Ok(None));
        assert_eq!(folder.newest_tags(old.clone()), Ok(old.clone()));
        let sent = make(folder.path.join("sent")).unwrap();
        let signed = pack(&Signed::Tags(new.clone().unwrap()));
        write(&sent.join("tags-1"), signed).unwrap();
        // Freenet does not find the list, gives an old one, and gives a newer one.
        let newer = list(3, &["music"]);
        assert_eq!(folder.newest_tags(None), Ok(new.clone()));
        assert_eq!(folder.newest_tags(old), Ok(new));
        assert_eq!(folder.newest_tags(newer.clone()), Ok(newer));
        fs::write(sent.join("tags-2"), "damaged").unwrap();
        assert!(folder.newest_tags(None).is_err());
        fs::remove_dir_all(&folder.path).unwrap();
    }

    #[test]
    fn the_newest_ban_of_a_key_counts_wherever_it_is() {
        let folder = folder_on_disk("bans");
        let stolen = public(&key(77));
        let [short, whole, other] = [
            (stolen, 5, vec![member(1).id()]),
            (stolen, 6, vec![member(1).id(), member(2).id()]),
            (member(3).id(), 9, vec![]),
        ]
        .map(|(key, day, keep)| ban_issuer(&admin(), key, &keep, day, ""));
        let mut all = Everything {
            unmoved: BTreeSet::new(),
            lists: vec![(List::Front, IndexState::default())],
            threads: vec![],
        };
        assert_eq!(folder.banned(&all, &stolen), Ok(None));
        all.lists[0].1.moderation = Moderation::from_ban(short.clone());
        assert_eq!(folder.banned(&all, &stolen), Ok(Some(short.clone())));
        // No box has the corrected list yet.
        let sent = make(folder.path.join("sent")).unwrap();
        for (i, ban) in [&whole, &short, &other].into_iter().enumerate() {
            write(
                &sent.join(format!("ban-{i}")),
                pack(&Signed::Ban(ban.clone())),
            )
            .unwrap();
        }
        fs::write(sent.join("ban-3.new"), "half").unwrap();
        assert_eq!(folder.banned(&all, &stolen), Ok(Some(whole.clone())));
        fs::write(sent.join("ban-4"), "damaged").unwrap();
        assert!(folder.banned(&all, &stolen).is_err());
        fs::remove_dir_all(&folder.path).unwrap();
        assert!(arrived(&Moderation::from_ban(whole.clone()), &whole));
        assert!(!arrived(&Moderation::from_ban(short), &whole));
        assert!(!arrived(&Moderation::default(), &whole));
    }

    #[test]
    fn a_new_list_of_tags_or_webui_always_counts() {
        // This clock is behind.
        assert_eq!(later(Some(1_000), 500), 1_001);
        assert_eq!(later(Some(1_000), 2_000), 2_000);
        let file = std::env::temp_dir().join(format!("freechan-version-{}", std::process::id()));
        let _ = fs::remove_file(&file);
        let versions = [1_000, 10, 10, 2_000].map(|now| next_version(&file, now).unwrap());
        fs::write(&file, "damaged").unwrap();
        assert!(next_version(&file, 3_000).is_err());
        fs::remove_file(&file).unwrap();
        assert_eq!(versions, [1_000, 1_001, 1_002, 2_000]);
    }
}
