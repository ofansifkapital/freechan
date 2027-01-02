//! The boxes of a board, and what to do after a move.
//!
//! When the rules of a contract change, each of its boxes gets a new address, and starts empty.
//! Whoever opens a page then reads the older boxes too, and carries what the new one lacks into it.
//! They need no key, because the new contract checks every signature.

use crate::{board::address, contract, Board, Id, List, Node};
use freechan_common::v2::{pack, Contents, DeltaPayload, Moderation};
use freechan_index::IndexState;
use freechan_profile::ProfileState;
use freechan_reputation::ReputationState;
use freechan_thread_shard::ThreadShardState;
use freenet_stdlib::prelude::{CodeHash, ContractCode, ContractInstanceId, ContractKey};
use serde::Serialize;
use std::collections::BTreeSet;

type Settings<P> = <<P as Place>::Held as Contents>::Settings;

/// One box of a board, without its address, which a move changes.
pub trait Place {
    type Held: Contents<Settings: Serialize>;
    /// The name of its built contract.
    const PROGRAM: &'static str;

    fn address(&self, board: &Board) -> ContractKey;
    fn settings(&self, board: &Board) -> Settings<Self>;

    /// Whether the contracts of this board have such a box.
    fn exists(&self, _board: &Board) -> bool {
        true
    }

    /// Anyone can make an empty box, also in the place of one that was not carried yet.
    fn has_begun(&self, _held: &Self::Held) -> bool {
        true
    }
}

impl Place for List {
    type Held = IndexState;
    const PROGRAM: &'static str = "index";

    fn address(&self, board: &Board) -> ContractKey {
        board.list(self)
    }

    fn settings(&self, board: &Board) -> Settings<Self> {
        board.index_params(self.page())
    }

    fn has_begun(&self, held: &IndexState) -> bool {
        *self != List::Front || held.tags.is_some()
    }
}

/// Holds the thread with this ID.
#[derive(Clone, Copy)]
pub struct ThreadBox(pub Id);

impl Place for ThreadBox {
    type Held = ThreadShardState;
    const PROGRAM: &'static str = "thread";

    fn address(&self, board: &Board) -> ContractKey {
        board.thread(self.0)
    }

    fn settings(&self, board: &Board) -> Settings<Self> {
        board.thread_params(self.0)
    }

    fn has_begun(&self, held: &ThreadShardState) -> bool {
        held.op.is_some()
    }
}

/// Holds what the members think of each other. A board has one.
#[derive(Clone, Copy)]
pub struct ReputationBox;

impl Place for ReputationBox {
    type Held = ReputationState;
    const PROGRAM: &'static str = "reputation";

    fn address(&self, board: &Board) -> ContractKey {
        let code = board.contracts.reputation.as_deref();
        let code = code.expect("a board has this box since its threads have ballots");
        address(code, &self.settings(board))
    }

    fn settings(&self, board: &Board) -> Settings<Self> {
        board.reputation_params()
    }

    fn exists(&self, board: &Board) -> bool {
        board.contracts.reputation.is_some()
    }
}

/// Holds the newest posts of this member.
#[derive(Clone, Copy)]
pub struct ProfileBox(pub Id);

impl Place for ProfileBox {
    type Held = ProfileState;
    const PROGRAM: &'static str = "profile";

    fn address(&self, board: &Board) -> ContractKey {
        let code = board.contracts.profile.as_deref();
        let code = code.expect("no webUI with profiles is built for a board without them");
        address(code, &self.settings(board))
    }

    fn settings(&self, board: &Board) -> Settings<Self> {
        board.profile_params(self.0)
    }

    fn exists(&self, board: &Board) -> bool {
        board.contracts.profile.is_some()
    }
}

/// Adds these contents to a box, and makes it first if Freenet does not have it. `code` gives the
/// built contract with this name.
pub async fn deliver<P: Place>(
    node: &mut Node,
    board: &Board,
    code: &impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    place: &P,
    contents: &P::Held,
) -> Result<(), String> {
    if node
        .update(place.address(board), pack(contents))
        .await
        .is_ok()
    {
        return Ok(());
    }
    make(node, board, code, place, contents).await
}

/// As `deliver`, for a box that is new: Freenet looks for one that it does not have before it
/// changes it, and that takes seconds. If the box is there all the same, this adds to it.
pub(crate) async fn make<P: Place>(
    node: &mut Node,
    board: &Board,
    code: &impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    place: &P,
    contents: &P::Held,
) -> Result<(), String> {
    let code = code(P::PROGRAM).await?;
    let hash: CodeHash = *ContractCode::from(&code[..]).hash();
    if hash != *place.address(board).code_hash() {
        return Err(format!(
            "the file of the contract \"{}\" is damaged",
            P::PROGRAM
        ));
    }
    let settings = pack(&place.settings(board));
    node.put(contract(&code, settings), pack(contents)).await
}

/// The contents of a box, or of its newest predecessor if Freenet cannot find it. The older box
/// stays as it is, and what is in it goes into the new one.
pub async fn open<P: Place>(
    node: &mut Node,
    board: &Board,
    code: &impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    place: &P,
) -> Result<Option<P::Held>, String> {
    let (new, old) = newest(node, board, place).await?;
    let Some(old) = old else { return Ok(new) };
    let bans = bans(node, board).await?;
    let new = new.unwrap_or_default();
    let (whole, missing) = carry(&place.settings(board), &new, [&old], &bans);
    if let Some(missing) = missing {
        deliver(node, board, code, place, &missing).await?;
    }
    Ok(Some(whole))
}

/// What the new box holds, and if that is nothing of use, its newest predecessor.
async fn newest<P: Place>(
    node: &mut Node,
    board: &Board,
    place: &P,
) -> Result<(Option<P::Held>, Option<P::Held>), String> {
    let new: Option<P::Held> = node.read(place.address(board).id()).await?;
    if new.as_ref().is_some_and(|new| place.has_begun(new)) {
        return Ok((new, None));
    }
    for older in addresses(board, place).into_iter().skip(1) {
        let old = node.read(&older).await?;
        if old.as_ref().is_some_and(|old| place.has_begun(old)) {
            return Ok((new, old));
        }
    }
    Ok((new, None))
}

/// What a box and all its predecessors hold together, for when somebody may have made the new box
/// before the older ones were carried. `bans` are those of the front page.
pub(crate) async fn read_whole<P: Place + Copy>(
    node: &mut Node,
    board: &Board,
    code: &impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    place: &P,
    bans: &Moderation,
) -> Result<Option<P::Held>, String> {
    let boxes = gather(node, board, [*place]).await?.remove(0);
    let (whole, missing) = boxes.whole(board, bans).unzip();
    if let Some(missing) = missing.flatten() {
        // If this fails, whoever needs the box next does it.
        let _ = deliver(node, board, code, place, &missing).await;
    }
    Ok(whole)
}

/// Those of the front page, which must go along with whatever is carried.
async fn bans(node: &mut Node, board: &Board) -> Result<Moderation, String> {
    let (new, old) = newest(node, board, &List::Front).await?;
    let mut bans = Moderation::default();
    for front in new.into_iter().chain(old) {
        bans.add(front.moderation);
    }
    Ok(bans)
}

/// Where a box is, and then where it was before each move. A move need not change every contract.
pub(crate) fn addresses(board: &Board, place: &impl Place) -> Vec<ContractInstanceId> {
    let mut all = vec![*place.address(board).id()];
    for older in board.before().filter(|older| place.exists(older)) {
        let address = *place.address(&older).id();
        if !all.contains(&address) {
            all.push(address);
        }
    }
    all
}

/// Puts the contents of older boxes together with those of the new one, by the rules of the new
/// one. Returns the whole, and what the new box lacks of it. `bans` are those of the front page: an
/// older box has not heard of a ban since the move, and a ban can miss a new one too.
pub fn carry<'a, C: Contents + 'a>(
    settings: &C::Settings,
    new: &C,
    older: impl IntoIterator<Item = &'a C>,
    bans: &Moderation,
) -> (C, Option<C>) {
    let mut old = C::default();
    // First, or a record that they remove could replace a good one.
    for ban in bans.bans.values() {
        let ban = DeltaPayload::Ban(ban.clone());
        old.add(C::from_change(ban).expect("every box takes bans"));
    }
    older.into_iter().for_each(|one| old.add(one.clone()));
    loop {
        let mut all = new.clone();
        all.add(old.clone());
        all.settle();
        let more = without(all, new);
        // The new rules may refuse what the older ones took. That must not keep the rest out, nor
        // take its place.
        let good = allowed(more.clone(), settings);
        let refused = without(more, &good);
        let rest = without(old.clone(), &refused);
        if rest != old {
            old = rest;
            continue;
        }
        let mut whole = new.clone();
        whole.add(good);
        whole.settle();
        let missing = without(whole.clone(), new);
        let missing = (missing != C::default()).then_some(missing);
        return (whole, missing);
    }
}

fn without<C: Contents>(mut all: C, known: &C) -> C {
    let mut records = BTreeSet::new();
    known.clone().retain(&mut |r| records.insert(r.to_vec()));
    all.retain(&mut |r| !records.contains(r));
    all
}

/// The records that pass the check of the new contract.
fn allowed<C: Contents>(some: C, settings: &C::Settings) -> C {
    if some.check(settings).is_ok() {
        return some;
    }
    let mut count = 0;
    some.clone().retain(&mut |_| {
        count += 1;
        true
    });
    let mut good = C::default();
    if count > 1 {
        for first in [true, false] {
            let (mut half, mut i) = (some.clone(), 0);
            half.retain(&mut |_| {
                i += 1;
                (i <= count / 2) == first
            });
            good.add(allowed(half, settings));
        }
    }
    good
}

/// Reads many boxes with all their predecessors, and returns them in the same order.
pub async fn gather<P: Place>(
    node: &mut Node,
    board: &Board,
    places: impl IntoIterator<Item = P>,
) -> Result<Vec<Gathered<P>>, String> {
    let new = |place| Gathered::new(board, place);
    let mut all: Vec<_> = places.into_iter().map(new).collect();
    let addresses: Vec<_> = all.iter().flat_map(Gathered::addresses).collect();
    let mut found = node.read_all(&addresses).await?.into_iter();
    for one in &mut all {
        let addresses: Vec<_> = one.addresses().collect();
        for (address, held) in addresses.iter().zip(&mut found) {
            one.answer(address, held);
        }
    }
    Ok(all)
}

/// Whether the new box has everything that the older ones have.
pub(crate) async fn has_all<P: Place + Clone>(
    node: &mut Node,
    board: &Board,
    place: &P,
) -> Result<bool, String> {
    let bans = bans(node, board).await?;
    let boxes = gather(node, board, [place.clone()]).await?.remove(0);
    let whole = boxes.whole(board, &bans);
    Ok(boxes.is_there() && whole.is_some_and(|(_, missing)| missing.is_none()))
}

/// The contents of a box and of its predecessors, as they arrive one after the other.
pub struct Gathered<P: Place> {
    pub place: P,
    /// The new one first.
    boxes: Vec<(ContractInstanceId, Answer<P::Held>)>,
}

enum Answer<C> {
    Waiting,
    Missing,
    /// It was missing, and was sent what the older boxes have.
    Sent,
    Held(C),
}

impl<C> Answer<C> {
    fn held(&self) -> Option<&C> {
        match self {
            Self::Held(held) => Some(held),
            _ => None,
        }
    }
}

impl<P: Place> Gathered<P> {
    pub fn new(board: &Board, place: P) -> Self {
        let boxes = addresses(board, &place).into_iter();
        Self {
            boxes: boxes.map(|a| (a, Answer::Waiting)).collect(),
            place,
        }
    }

    /// The new one first.
    pub fn addresses(&self) -> impl Iterator<Item = ContractInstanceId> + '_ {
        self.boxes.iter().map(|(address, _)| *address)
    }

    /// For when the boxes are asked for once more. A new box that was missing may be there now.
    pub fn ask_again(&mut self) {
        if let Some((_, answer @ (Answer::Missing | Answer::Sent))) = self.boxes.first_mut() {
            *answer = Answer::Waiting;
        }
    }

    /// Notes what a box holds. `None` if Freenet cannot find it.
    pub fn answer(&mut self, from: &ContractInstanceId, held: Option<P::Held>) {
        for (_, answer) in self.boxes.iter_mut().filter(|(a, _)| a == from) {
            match (&held, &answer) {
                (None, Answer::Sent) => {}
                _ => *answer = held.clone().map_or(Answer::Missing, Answer::Held),
            }
        }
    }

    /// Notes that the new box was sent what it lacks of this whole. One that is missing gets it only
    /// once, until it is asked for again.
    pub fn sent(&mut self, whole: P::Held) {
        let answer = match self.is_there() {
            true => Answer::Held(whole),
            false => Answer::Sent,
        };
        if let Some((_, first)) = self.boxes.first_mut() {
            *first = answer;
        }
    }

    /// Whether Freenet has the new box.
    pub fn is_there(&self) -> bool {
        matches!(self.boxes.first(), Some((_, Answer::Held(_))))
    }

    /// Whether every box has answered.
    pub fn is_complete(&self) -> bool {
        let waits = |(_, answer): &(_, Answer<_>)| matches!(answer, Answer::Waiting);
        !self.boxes.iter().any(waits)
    }

    /// As `carry`. `None` if no box has anything yet. What the new box lacks is only known once it
    /// has answered.
    pub fn whole(&self, board: &Board, bans: &Moderation) -> Option<(P::Held, Option<P::Held>)> {
        self.whole_with(board, bans, None)
    }

    /// Everything that has arrived.
    pub(crate) fn held(&self) -> impl Iterator<Item = &P::Held> {
        self.boxes.iter().filter_map(|(_, answer)| answer.held())
    }

    /// With something more that the new box may lack.
    pub(crate) fn whole_with(
        &self,
        board: &Board,
        bans: &Moderation,
        more: Option<P::Held>,
    ) -> Option<(P::Held, Option<P::Held>)> {
        let first = self.boxes.first();
        let known = !matches!(first, Some((_, Answer::Waiting | Answer::Sent)));
        let new = first.and_then(|(_, answer)| answer.held().cloned());
        let older = self.boxes.iter().skip(1);
        let older = older.filter_map(|(_, answer)| answer.held().cloned());
        let older: Vec<_> = older.chain(more).collect();
        if new.is_none() && older.is_empty() {
            return None;
        }
        let new = new.unwrap_or_default();
        let (whole, missing) = carry(&self.place.settings(board), &new, &older, bans);
        Some((whole, missing.filter(|_| known)))
    }
}
