//! Keeping boxes in the reader's own node: the pages that everyone keeps, and what somebody chose: threads
//! with their files, and the posts of a member. Each box has a `freechan-delegate` of its own. Whoever opens a
//! kept thread again brings its keeping up to date.

use crate::{
    file::{is_ours, is_shown, path, MAX_FILE, MAX_PREVIEW},
    moved::{addresses, has_all},
    node::PATIENCE,
    Board, Id, Node, Place, ProfileBox, ThreadBox,
};
use freechan_common::v2::{pack, Attachment, File};
use freechan_delegate::{
    keep, settings, CHANGED, DONE, FAILED, FORGET, LEAVE, NOTE, NO_NOTE, READ,
};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

/// Files to load at the same time.
const AT_ONCE: usize = 8;
/// For these, at first. Freenet looks a minute for a box that is missing, and a post can name many. They
/// come last.
const FIRST: Duration = Duration::from_secs(10);

/// A box that somebody can choose to keep.
pub trait Chosen: Place + Clone {
    /// Of the thread or the member. The delegates of its files are made with this.
    fn id(&self) -> Id;
}

impl Chosen for ThreadBox {
    fn id(&self) -> Id {
        self.0
    }
}

/// It has no files. The threads in it are not kept along.
impl Chosen for ProfileBox {
    fn id(&self) -> Id {
        self.0
    }
}

/// What the delegate of such a box notes about the files.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)] // So that a later version can read old notes.
struct Kept {
    /// By address. False until its delegate has it, so that nothing is forgotten when the page closes.
    files: BTreeMap<Id, bool>,
    /// The claims of posts that were not true, so that nobody loads these files again.
    refused: BTreeSet<Id>,
    /// Files that Freenet did not find soon. They come last.
    late: BTreeSet<Id>,
    /// Somebody is letting go of the thread, or was interrupted.
    leaving: bool,
}

/// What a post says about a file, and whether it is a preview.
type Claim = (File, bool);

fn id(claim: &Claim) -> Id {
    Id::new(blake3::hash(&pack(claim)).into())
}

/// The files that a page shows, by address. Two posts can say different things about one box.
fn claims(files: &[Attachment]) -> BTreeMap<Id, Vec<Claim>> {
    let mut all: BTreeMap<Id, Vec<Claim>> = BTreeMap::new();
    for one in files {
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
            // The page closed while it was being added or removed. Or the note is damaged.
            self.let_go(node, address, &[], &[]).await?;
            return Ok(None);
        }
        Ok(Some(said[1..].to_vec()))
    }

    /// Keeps this box from now on, without a note.
    pub async fn keep(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
        of: &[u8],
    ) -> Result<(), String> {
        let ended = self.add(node, address, of, &[]).await;
        if ended.is_err() {
            // A damaged note cannot be replaced, only deleted. Then it works the next time.
            tell(node, &self.delegate(address, of), &[FORGET])
                .await
                .ok();
        }
        ended
    }

    async fn add(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
        of: &[u8],
        note: &[u8],
    ) -> Result<(), String> {
        let delegate = self.delegate(address, of);
        // Not only when it is missing: after a question to one that is, a node refuses the next for a while.
        node.add_delegate(&delegate).await?;
        match tell(node, &delegate, &keep(&[], note)).await? {
            Some(said) if said[0] == DONE => Ok(()),
            _ => Err(BUSY.into()),
        }
    }

    /// Lets go of a box, if this is still its note. Otherwise returns false.
    async fn let_go(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
        of: &[u8],
        note: &[u8],
    ) -> Result<bool, String> {
        let delegate = self.delegate(address, of);
        match tell(node, &delegate, &[&[FORGET], note].concat()).await? {
            Some(said) if said[0] == CHANGED => return Ok(false),
            Some(_) => remove(node, &delegate).await?,
            None => {}
        }
        Ok(true)
    }

    /// Keeps a box that everyone keeps. After a move, lets go of the older one once the new one has all of it.
    pub async fn keep_page<P: Place + Clone>(
        &self,
        node: &mut Node,
        board: &Board,
        place: &P,
    ) -> Result<(), String> {
        let boxes = addresses(board, place);
        self.keep(node, &boxes[0], &[]).await?;
        for older in &boxes[1..] {
            if self.note(node, older).await?.is_some() && has_all(node, board, place).await? {
                self.let_go(node, older, &[], &[]).await?;
            }
        }
        Ok(())
    }

    /// The notes about this box, and about older ones from before a move.
    async fn notes(
        &self,
        node: &mut Node,
        board: &Board,
        place: &impl Place,
    ) -> Result<Vec<(ContractInstanceId, Vec<u8>)>, String> {
        let mut all = vec![];
        for address in addresses(board, place) {
            if let Some(note) = self.note(node, &address).await? {
                all.push((address, note));
            }
        }
        Ok(all)
    }

    pub async fn is_kept(
        &self,
        node: &mut Node,
        board: &Board,
        place: &impl Chosen,
    ) -> Result<bool, String> {
        let notes = self.notes(node, board, place).await?;
        Ok(!notes.is_empty() && !is_leaving(&notes))
    }

    /// Changes the note of a thread that is kept, and `was` with it. If another tab has done that meanwhile,
    /// this lets go of the files that the other does not count as kept, and returns false if the thread is not kept any more.
    async fn write(
        &self,
        node: &mut Node,
        address: &ContractInstanceId,
        of: &[u8],
        was: &mut Vec<u8>,
        kept: &Kept,
    ) -> Result<bool, String> {
        let note = pack(kept);
        let said = tell(node, &self.delegate(address, &[]), &keep(was, &note)).await?;
        let now = match said {
            Some(said) if said[0] == DONE => {
                *was = note;
                return Ok(true);
            }
            Some(_) => self.note(node, address).await?,
            None => None,
        };
        let theirs = now.as_deref().map(unpack).unwrap_or_default();
        for (file, _) in kept.files.iter().filter(|(_, done)| **done) {
            // If the other tab has just added it too, its next visit repairs that.
            if theirs.files.get(file) != Some(&true) {
                self.let_go(node, &box_of(file), of, &[]).await?;
            }
        }
        match now {
            Some(_) if !theirs.leaving => Err(BUSY.into()),
            _ => Ok(false),
        }
    }

    /// Keeps a box with all files that its page shows, and lets go of those that it no longer shows.
    /// Without `begin`, only if somebody keeps the box already. `load` reads a file from the node, or gives
    /// `None` if it has more bytes than a limit. `say` tells whether to go on. The answer is `None` if nobody
    /// keeps the box, or not any more. What fails here is done the next time.
    #[allow(clippy::too_many_arguments)]
    pub async fn keep_chosen(
        &self,
        node: &mut Node,
        board: &Board,
        place: &impl Chosen,
        files: &[Attachment],
        begin: bool,
        load: &impl AsyncFn(String, usize) -> Result<Option<Vec<u8>>, String>,
        mut say: impl FnMut(Progress) -> bool,
    ) -> Result<Option<Progress>, String> {
        let (address, id_of) = (*place.address(board).id(), place.id());
        let of = &id_of[..];
        let mut notes = self.notes(node, board, place).await?;
        if is_leaving(&notes) {
            self.leave(node, id_of, std::mem::take(&mut notes)).await?;
        }
        if notes.is_empty() && !begin {
            return Ok(None);
        }
        let mut kept = Kept::default();
        for (_, note) in &notes {
            let note = unpack(note);
            kept.refused.extend(&note.refused);
            kept.late.extend(&note.late);
            for (file, done) in &note.files {
                *kept.files.entry(*file).or_default() |= done;
            }
        }
        let mut claims = claims(files);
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
        kept.late.retain(|file| claims.contains_key(file));
        // First of all, so that no file is ever kept without a note about it.
        let mut was = pack(&kept);
        if let Some((_, note)) = notes.iter().find(|(a, _)| *a == address) {
            was = note.clone();
            if !self.write(node, &address, of, &mut was, &kept).await? {
                return Ok(None);
            }
        } else {
            self.add(node, &address, &[], &was).await?;
        }
        for (older, note) in notes.iter().filter(|(a, _)| *a != address) {
            if has_all(node, board, place).await? {
                self.let_go(node, older, &[], note).await?;
            }
        }

        let gone = |file: &Id| !claims.contains_key(file);
        let unwanted: Vec<Id> = kept.files.keys().copied().filter(gone).collect();
        for file in &unwanted {
            self.let_go(node, &box_of(file), of, &[]).await?;
            kept.files.remove(file);
        }
        // What it let go of must not stay in the note, also when there is nothing to add.
        if !unwanted.is_empty() && !self.write(node, &address, of, &mut was, &kept).await? {
            return Ok(None);
        }
        let of_kind = |kept: &Kept, done| -> Vec<Id> {
            let files = kept.files.iter().filter(|(_, d)| **d == done);
            files.map(|(file, _)| *file).collect()
        };
        let old = of_kind(&kept, true);
        let open = of_kind(&kept, false).into_iter();
        let (mut late, mut open): (Vec<_>, Vec<_>) = open.partition(|f| kept.late.contains(f));
        let mut missing = 0;
        if !say(kept.progress(missing)) {
            return Ok(None);
        }
        for patience in [FIRST, PATIENCE] {
            for part in open.chunks(AT_ONCE) {
                let boxes: Vec<_> = part.iter().map(box_of).collect();
                let found = node.boxes(&boxes, patience).await?;
                for ((file, address), found) in part.iter().zip(&boxes).zip(found) {
                    let (program, contents) = match found {
                        Some(Some(found)) => found,
                        None if patience == FIRST => {
                            late.push(*file);
                            kept.late.insert(*file);
                            continue;
                        }
                        _ => {
                            missing += 1;
                            continue;
                        }
                    };
                    match judge(&claims[file], &program, &contents, load).await {
                        Some(true) => {
                            self.keep(node, address, of).await?;
                            kept.files.insert(*file, true);
                            kept.late.remove(file);
                        }
                        Some(false) => {
                            kept.refused.extend(claims[file].iter().map(id));
                            kept.files.remove(file);
                        }
                        None => missing += 1,
                    }
                }
                if !self.write(node, &address, of, &mut was, &kept).await?
                    || !say(kept.progress(missing))
                {
                    return Ok(None);
                }
            }
            open = std::mem::take(&mut late);
        }
        // A node with a full disk can have lost one. This changes nothing for one that is still there.
        for part in old.chunks(AT_ONCE) {
            for file in part {
                let delegate = self.delegate(&box_of(file), of);
                if !matches!(tell(node, &delegate, &keep(&[], &[])).await, Ok(Some(_))) {
                    kept.files.insert(*file, false);
                    missing += 1;
                }
            }
            // Also when nothing has changed: another tab may have let go meanwhile.
            if !self.write(node, &address, of, &mut was, &kept).await?
                || !say(kept.progress(missing))
            {
                return Ok(None);
            }
        }
        Ok(Some(kept.progress(missing)))
    }

    /// Lets go of a box and its files. Fails if another tab adds some meanwhile.
    pub async fn let_go_of_chosen(
        &self,
        node: &mut Node,
        board: &Board,
        place: &impl Chosen,
    ) -> Result<(), String> {
        let notes = self.notes(node, board, place).await?;
        self.leave(node, place.id(), notes).await
    }

    async fn leave(
        &self,
        node: &mut Node,
        of: Id,
        notes: Vec<(ContractInstanceId, Vec<u8>)>,
    ) -> Result<(), String> {
        // First a mark in all of them. It stops a tab that is adding files, and whoever comes next finishes this.
        let (mut files, mut marked) = (BTreeSet::new(), vec![]);
        for (address, note) in notes {
            let mut kept = unpack(&note);
            files.extend(kept.files.keys().copied());
            kept.files.values_mut().for_each(|done| *done = false);
            kept.leaving = true;
            let mark = pack(&kept);
            let delegate = self.delegate(&address, &[]);
            match tell(node, &delegate, &keep(&note, &mark)).await {
                Ok(None) => continue,
                Ok(Some(said)) if said[0] == DONE => {}
                Ok(Some(_)) => return Err(BUSY.into()),
                // The box may be gone. The note is there all the same.
                Err(why) => {
                    if self.note(node, &address).await?.as_ref() != Some(&mark) {
                        return Err(why);
                    }
                }
            }
            marked.push((address, mark));
        }
        for file in &files {
            self.let_go(node, &box_of(file), &of[..], &[]).await?;
        }
        // Last, because they know the files.
        for (address, mark) in marked {
            let ended = self.let_go(node, &address, &[], &mark).await?;
            if !ended && self.note(node, &address).await?.is_some() {
                return Err(BUSY.into());
            }
        }
        Ok(())
    }
}

const BUSY: &str = "Another tab is changing what is kept. Try again.";

fn is_leaving(notes: &[(ContractInstanceId, Vec<u8>)]) -> bool {
    notes.iter().any(|(_, note)| unpack(note).leaving)
}

fn unpack(note: &[u8]) -> Kept {
    crate::read(note).unwrap_or_default()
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
        Some(Some((&(DONE | NOTE | NO_NOTE | CHANGED), _))) => Ok(said),
        Some(Some((&FAILED, why))) => Err(String::from_utf8_lossy(why).into()),
        Some(_) => Err("Your Freenet node gave an answer that makes no sense here.".into()),
    }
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
