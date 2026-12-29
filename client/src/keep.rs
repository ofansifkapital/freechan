//! Keeping boxes in the reader's own node: the pages that everyone keeps, and the threads that
//! somebody chose, with their files. Each box has a `freechan-delegate` of its own. Whoever opens a
//! kept thread again brings its keeping up to date.

use crate::{
    file::{is_ours, is_shown, path, MAX_FILE, MAX_PREVIEW},
    moved::addresses,
    Board, Body, Id, Node, Place, ThreadBox, ThreadPage,
};
use freechan_common::v2::{pack, File};
use freechan_delegate::{settings, DONE, FAILED, FORGET, KEEP, LEAVE, NOTE, NO_NOTE, READ};
use freechan_thread_shard::ThreadShardState;
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Files to load at the same time.
const AT_ONCE: usize = 4;

/// What the delegate of a thread notes about the files.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Kept {
    /// By address. False until its delegate has it, so that nothing is forgotten when the page closes.
    files: BTreeMap<Id, bool>,
    /// The claims of posts that were not true, so that nobody loads these files again.
    refused: BTreeSet<Id>,
}

/// What a post says about a file, and whether it is a preview.
type Claim = (File, bool);

fn id(claim: &Claim) -> Id {
    Id::new(blake3::hash(&pack(claim)).into())
}

/// The files that the page shows, by address. Two posts can say different things about one box.
fn claims(page: &ThreadPage) -> BTreeMap<Id, Vec<Claim>> {
    let mut all: BTreeMap<Id, Vec<Claim>> = BTreeMap::new();
    let attached = page.posts.iter().filter_map(|post| match &post.body {
        Body::Shown { attachment, .. } => attachment.as_ref(),
        Body::Hidden(_) => None,
    });
    for one in attached {
        let preview = one.preview.iter().map(|file| (file.clone(), true));
        for claim in [(one.file.clone(), false)].into_iter().chain(preview) {
            all.entry(claim.0.address).or_default().push(claim);
        }
    }
    all
}

/// How far the keeping of a thread is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    /// Files that are kept.
    pub kept: usize,
    /// Files that Freenet did not find yet.
    pub missing: usize,
    /// Of this many.
    pub of: usize,
}

impl Kept {
    fn progress(&self, missing: usize) -> Progress {
        Progress {
            kept: self.files.values().filter(|kept| **kept).count(),
            missing,
            of: self.files.len(),
        }
    }
}

/// Give each call a connection of its own. On one that has asked for a delegate that is missing, a node
/// refuses the next question to it for a while.
#[derive(Clone)]
pub struct Keeper {
    code: DelegateCode<'static>,
    owner: [u8; 32],
}

impl Keeper {
    /// `code` is the built delegate, and `owner` the box of the webUI, or `None` for a program
    /// outside the browser.
    pub fn new(code: Vec<u8>, owner: Option<&ContractInstanceId>) -> Self {
        Self {
            code: DelegateCode::from(code),
            owner: owner.map_or([0; 32], |page| **page),
        }
    }

    /// `of` is the thread of a file: two threads can have the same one.
    fn delegate(&self, address: &ContractInstanceId, of: &[u8]) -> Delegate<'static> {
        let settings = Parameters::from(settings(**address, self.owner, of));
        Delegate::from((&self.code, &settings)).into_owned()
    }

    /// The note, or `None` if nothing keeps this box.
    async fn note(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
    ) -> Result<Option<Vec<u8>>, String> {
        let delegate = self.delegate(address, &[]);
        let Some(said) = tell(node, &delegate, &[READ]).await? else {
            return Ok(None);
        };
        if said[0] == NO_NOTE {
            // The page closed while it was being added or removed.
            remove(node, &delegate).await?;
            return Ok(None);
        }
        Ok(Some(said[1..].to_vec()))
    }

    /// Keeps this box from now on, with a new note.
    pub async fn keep(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
        of: &[u8],
        note: &[u8],
    ) -> Result<(), String> {
        let delegate = self.delegate(address, of);
        let message = [&[KEEP], note].concat();
        // Not only when it is missing: after a question to one that is, a node refuses the next for a while.
        node.add_delegate(&delegate).await?;
        let said = tell(node, &delegate, &message).await?;
        said.map(drop).ok_or("Another tab let go of it.".into())
    }

    pub async fn let_go(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
        of: &[u8],
    ) -> Result<(), String> {
        let delegate = self.delegate(address, of);
        match tell(node, &delegate, &[FORGET]).await? {
            Some(_) => remove(node, &delegate).await,
            None => Ok(()),
        }
    }

    /// Keeps a box that everyone keeps. After a move, lets go of the older one once the new one is there.
    pub async fn keep_page<P: Place>(
        &self,
        node: &mut Node,
        board: &Board,
        place: &P,
    ) -> Result<(), String> {
        let boxes = addresses(board, place);
        self.keep(node, &boxes[0], &[], &[]).await?;
        for older in &boxes[1..] {
            if self.note(node, older).await?.is_some() {
                let new: Option<P::Held> = node.read(&boxes[0]).await?;
                if new.is_some_and(|new| place.has_begun(&new)) {
                    self.let_go(node, older, &[]).await?;
                }
            }
        }
        Ok(())
    }

    /// The notes about this thread: of its box, and of older ones from before a move.
    async fn notes(
        &self,
        node: &mut Node,
        board: &Board,
        thread: Id,
    ) -> Result<Vec<(ContractInstanceId, Kept)>, String> {
        let mut all = vec![];
        for address in addresses(board, &ThreadBox(thread)) {
            if let Some(note) = self.note(node, &address).await? {
                all.push((address, crate::read(&note).unwrap_or_default()));
            }
        }
        Ok(all)
    }

    pub async fn is_kept(
        &self,
        node: &mut Node,
        board: &Board,
        thread: Id,
    ) -> Result<bool, String> {
        Ok(!self.notes(node, board, thread).await?.is_empty())
    }

    /// Changes the note of a thread that is kept. If another tab let go of it meanwhile, this lets go of
    /// the files too, and returns false.
    async fn write(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
        of: &[u8],
        kept: &Kept,
    ) -> Result<bool, String> {
        let message = [&[KEEP], &pack(kept)[..]].concat();
        if tell(node, &self.delegate(address, &[]), &message)
            .await?
            .is_some()
        {
            return Ok(true);
        }
        for file in kept.files.keys() {
            self.let_go(node, &box_of(file), of).await?;
        }
        Ok(false)
    }

    /// Keeps a thread with all files that its page shows, and lets go of those that it no longer
    /// shows. `load` reads a file from the node, or gives `None` if it has more bytes than a limit. `say` tells
    /// whether to go on. `None` if not, or if another tab let go of the thread. What fails here is
    /// done the next time.
    pub async fn keep_thread(
        &self,
        node: &mut Node,
        board: &Board,
        thread: Id,
        page: &ThreadPage,
        load: &impl AsyncFn(String, usize) -> Result<Option<Vec<u8>>, String>,
        mut say: impl FnMut(Progress) -> bool,
    ) -> Result<Option<Progress>, String> {
        let address = *board.thread(thread).id();
        let of = &thread[..];
        let notes = self.notes(node, board, thread).await?;
        let mut kept = Kept::default();
        for (_, note) in &notes {
            kept.refused.extend(&note.refused);
            for (file, done) in &note.files {
                *kept.files.entry(*file).or_default() |= done;
            }
        }
        let mut claims = claims(page);
        let current: BTreeSet<Id> = claims.values().flatten().map(id).collect();
        kept.refused.retain(|claim| current.contains(claim));
        claims.retain(|_, of_one| {
            of_one.retain(|claim| !kept.refused.contains(&id(claim)));
            !of_one.is_empty()
        });
        for file in claims.keys() {
            kept.files.entry(*file).or_default();
        }
        for (file, done) in &mut kept.files {
            *done &= claims.contains_key(file);
        }
        // First of all, so that no file is ever kept without a note about it.
        if !notes.iter().any(|(a, _)| *a == address) {
            self.keep(node, &address, &[], &pack(&kept)).await?;
        } else if !self.write(node, &address, of, &kept).await? {
            return Ok(None);
        }
        for (older, _) in notes.iter().filter(|(a, _)| *a != address) {
            if has_all(node, &address, page).await? {
                self.let_go(node, older, &[]).await?;
            }
        }

        let gone = |file: &Id| !claims.contains_key(file);
        let unwanted: Vec<Id> = kept.files.keys().copied().filter(gone).collect();
        for file in unwanted {
            self.let_go(node, &box_of(&file), of).await?;
            kept.files.remove(&file);
        }
        // What it let go of must not stay in the note, also when there is nothing to add.
        if !self.write(node, &address, of, &kept).await? {
            return Ok(None);
        }
        let open = |(file, kept): (&Id, &bool)| (!kept).then_some(*file);
        let open: Vec<Id> = kept.files.iter().filter_map(open).collect();
        let mut missing = 0;
        if !say(kept.progress(missing)) {
            return Ok(None);
        }
        for part in open.chunks(AT_ONCE) {
            let boxes: Vec<_> = part.iter().map(box_of).collect();
            let found = node.boxes(&boxes).await?;
            for ((file, address), found) in part.iter().zip(&boxes).zip(found) {
                let Some((program, contents)) = found else {
                    missing += 1;
                    continue;
                };
                match judge(&claims[file], &program, &contents, load).await {
                    Some(true) => {
                        self.keep(node, address, of, &[]).await?;
                        kept.files.insert(*file, true);
                    }
                    Some(false) => {
                        kept.refused.extend(claims[file].iter().map(id));
                        kept.files.remove(file);
                    }
                    None => missing += 1,
                }
            }
            if !self.write(node, &address, of, &kept).await? || !say(kept.progress(missing)) {
                return Ok(None);
            }
        }
        Ok(Some(kept.progress(missing)))
    }

    /// Lets go of a thread and its files.
    pub async fn let_go_of_thread(
        &self,
        node: &mut Node,
        board: &Board,
        thread: Id,
    ) -> Result<(), String> {
        for (address, note) in self.notes(node, board, thread).await? {
            for file in note.files.keys() {
                self.let_go(node, &box_of(file), &thread[..]).await?;
            }
            // Last, because it knows the files.
            self.let_go(node, &address, &[]).await?;
        }
        Ok(())
    }
}

fn box_of(address: &Id) -> ContractInstanceId {
    ContractInstanceId::new(address.into_array())
}

/// Ends what a delegate keeps. Freenet 1.0.0 cannot do that for a web page: it does nothing for the first, and
/// refuses the second. The node then holds the box until its disk is full.
async fn remove(node: &mut Node, delegate: &Delegate<'static>) -> Result<(), String> {
    node.remove_delegate(delegate).await?;
    // Last, because a node answers nothing more about a delegate for a while after it refuses something.
    tell(node, delegate, &[LEAVE]).await.ok();
    Ok(())
}

/// Tells a delegate something. `None` if the node does not have it.
async fn tell(
    node: &mut Node,
    delegate: &Delegate<'static>,
    message: &[u8],
) -> Result<Option<Vec<u8>>, String> {
    let said = node.tell_delegate(delegate, message.to_vec()).await?;
    match said.as_deref().map(<[u8]>::split_first) {
        None => Ok(None),
        Some(Some((&(DONE | NOTE | NO_NOTE), _))) => Ok(said),
        Some(Some((&FAILED, why))) => Err(String::from_utf8_lossy(why).into()),
        Some(_) => Err("Your Freenet node gave an answer that makes no sense here.".into()),
    }
}

/// Whether the new box of a thread has every post of this page. After a move, somebody must have
/// carried them there.
async fn has_all(
    node: &mut Node,
    address: &ContractInstanceId,
    page: &ThreadPage,
) -> Result<bool, String> {
    let held: Option<ThreadShardState> = node.read(address).await?;
    Ok(held.is_some_and(|held| {
        let first = held.op.as_ref().map(|post| post.post_id());
        let mut posts = page.posts.iter().map(|post| post.at.post_id);
        posts.all(|post| first == Some(post) || held.replies.contains_key(&post))
    }))
}

/// Whether a box is a file that the page would show, by what at least one post says. `None` if the node
/// does not give the file.
async fn judge(
    claims: &[Claim],
    program: &CodeHash,
    contents: &[u8],
    load: &impl AsyncFn(String, usize) -> Result<Option<Vec<u8>>, String>,
) -> Option<bool> {
    if !is_ours(program, contents) {
        return Some(false);
    }
    let mut known = true;
    for (file, preview) in claims {
        let limit = if *preview { MAX_PREVIEW } else { MAX_FILE };
        match load(path(&file.address, &file.name), limit).await {
            Ok(Some(bytes)) if is_shown(&bytes, file, *preview) => return Some(true),
            Ok(_) => {}
            Err(_) => known = false,
        }
    }
    known.then_some(false)
}
