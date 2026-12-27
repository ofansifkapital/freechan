//! What every box does in the same way with what arrives.

use super::{
    keep, pack, retain, BanRecord, DeltaEnvelope, DeltaPayload, TombstoneRecordV2, VoteRecord,
    Wanted, ENVELOPE_VERSION,
};
use crate::{Admin, Id};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The contents of a kind of box.
///
/// A single change and a whole copy take the same three steps. `check` looks at each record
/// by itself. `add` puts the records together by a fixed rule. `settle` then removes what the
/// bans and the limits do not allow. So copies agree once they have met, and one unwanted
/// record never keeps the others out.
pub trait Contents: Clone + Default + PartialEq + Serialize + DeserializeOwned {
    type Settings: DeserializeOwned;

    /// A single change, as contents that hold nothing else.
    fn from_change(change: DeltaPayload) -> Result<Self, String>;

    /// Goes through all records, always in the same order, and removes the unwanted ones.
    fn retain(&mut self, wanted: Wanted);

    /// Checks that each record is genuine and filed in its own place.
    fn check(&self, settings: &Self::Settings) -> Result<(), String>;

    /// Adds records that passed `check`.
    fn add(&mut self, new: Self);

    /// Removes what is not allowed. It never looks at the date of a ban, because the date of a
    /// post comes from its author, who can lie.
    fn settle(&mut self, settings: &Self::Settings);
}

pub fn filed(right: bool) -> Result<(), String> {
    right
        .then_some(())
        .ok_or("a record is filed in the wrong place".into())
}

fn read<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    ciborium::de::from_reader(bytes).map_err(|e| format!("cannot be read: {e}"))
}

/// Freenet passes the empty contents of a new box through every function.
fn contents<C: Contents>(bytes: &[u8]) -> Result<C, String> {
    if bytes.is_empty() {
        return Ok(C::default());
    }
    read(bytes)
}

pub fn is_valid<C: Contents>(settings: &[u8], state: &[u8]) -> Result<(), String> {
    let held: C = contents(state)?;
    let settings = read(settings)?;
    held.check(&settings)?;
    let mut settled = held.clone();
    settled.settle(&settings);
    if settled != held {
        return Err("holds records that are not allowed".into());
    }
    // Reading skips what it does not know, so it could hide megabytes of rubbish.
    if !state.is_empty() && pack(&held) != state {
        return Err("holds more than its records".into());
    }
    Ok(())
}

/// The contents after some changes and whole copies. They are valid if `state` was.
pub fn updated<'a, C: Contents>(
    settings: &[u8],
    state: &[u8],
    changes: impl Iterator<Item = &'a [u8]>,
) -> Result<Vec<u8>, String> {
    let settings = read(settings)?;
    let mut held: C = contents(state)?;
    // These were checked when they came in.
    let mut known = BTreeSet::new();
    held.retain(&mut |record| known.insert(record.to_vec()));
    for bytes in changes {
        let mut new = if bytes.first() == Some(&ENVELOPE_VERSION) {
            C::from_change(DeltaEnvelope::decode(bytes)?.payload)?
        } else {
            contents(bytes)?
        };
        new.retain(&mut |record| !known.contains(record));
        new.check(&settings)?;
        held.add(new);
    }
    held.settle(&settings);
    Ok(pack(&held))
}

/// Bytes of the summary for each group of records.
const GROUP: usize = 16;
const MAX_GROUPS: usize = 256;

fn hashes<C: Contents>(held: &mut C) -> Vec<blake3::Hash> {
    let mut hashes = Vec::new();
    held.retain(&mut |record| {
        hashes.push(blake3::hash(record));
        true
    });
    hashes
}

/// The hash of a record puts it in one of these groups.
fn group(hash: &blake3::Hash, groups: usize) -> usize {
    u16::from_le_bytes([hash.as_bytes()[0], hash.as_bytes()[1]]) as usize % groups
}

/// A hash of each group.
fn summed(hashes: &[blake3::Hash], groups: usize) -> Vec<[u8; GROUP]> {
    let mut sums = vec![blake3::Hasher::new(); groups];
    for hash in hashes {
        sums[group(hash, groups)].update(hash.as_bytes());
    }
    let short = |sum: &blake3::Hasher| std::array::from_fn(|i| sum.finalize().as_bytes()[i]);
    sums.iter().map(short).collect()
}

/// Copies compare this to see in which groups of records they differ.
pub fn summary<C: Contents>(state: &[u8]) -> Result<Vec<u8>, String> {
    let hashes = hashes(&mut contents::<C>(state)?);
    let groups = (hashes.len() / 4).clamp(1, MAX_GROUPS);
    Ok(summed(&hashes, groups).concat())
}

/// What a copy with this summary needs from ours: our records of each group that differs.
pub fn difference<C: Contents>(state: &[u8], theirs: &[u8]) -> Result<Vec<u8>, String> {
    let mut ours: C = contents(state)?;
    let (theirs, rest) = theirs.as_chunks::<GROUP>();
    if (1..=MAX_GROUPS).contains(&theirs.len()) && rest.is_empty() {
        let hashes = hashes(&mut ours);
        let sums = summed(&hashes, theirs.len());
        let mut hashes = hashes.iter().map(|hash| group(hash, theirs.len()));
        ours.retain(&mut |_| hashes.next().is_some_and(|g| sums[g] != theirs[g]));
    }
    let nothing = ours == C::default();
    Ok(if nothing { Vec::new() } else { pack(&ours) })
}

/// Makes a contract for Freenet from its contents.
#[macro_export]
macro_rules! contract_of {
    ($contract:ident, $contents:ty) => {
        pub struct $contract;

        /// `update_validates`: what an update returns is valid, so Freenet need not check every
        /// signature again.
        // Only in the built contract: a program that links two of them can export one at most.
        #[cfg_attr(
            all(target_family = "wasm", feature = "freenet-main-contract"),
            contract(update_validates)
        )]
        impl ContractInterface for $contract {
            fn validate_state(
                settings: Parameters<'static>,
                state: State<'static>,
                _related: RelatedContracts<'static>,
            ) -> Result<ValidateResult, ContractError> {
                $crate::v2::is_valid::<$contents>(settings.as_ref(), state.as_ref())
                    .map(|()| ValidateResult::Valid)
                    .map_err(ContractError::Other)
            }

            fn update_state(
                settings: Parameters<'static>,
                state: State<'static>,
                data: Vec<UpdateData<'static>>,
            ) -> Result<UpdateModification<'static>, ContractError> {
                let mut changes = Vec::new();
                for update in &data {
                    changes.push(match update {
                        UpdateData::Delta(change) => change.as_ref(),
                        UpdateData::State(copy) => copy.as_ref(),
                        _ => return Err(ContractError::Other("an unknown update".into())),
                    });
                }
                $crate::v2::updated::<$contents>(
                    settings.as_ref(),
                    state.as_ref(),
                    changes.into_iter(),
                )
                .map(|new| UpdateModification::valid(State::from(new)))
                .map_err(ContractError::Other)
            }

            fn summarize_state(
                _settings: Parameters<'static>,
                state: State<'static>,
            ) -> Result<StateSummary<'static>, ContractError> {
                $crate::v2::summary::<$contents>(state.as_ref())
                    .map(StateSummary::from)
                    .map_err(ContractError::Other)
            }

            fn get_state_delta(
                _settings: Parameters<'static>,
                state: State<'static>,
                summary: StateSummary<'static>,
            ) -> Result<StateDelta<'static>, ContractError> {
                $crate::v2::difference::<$contents>(state.as_ref(), summary.as_ref())
                    .map(StateDelta::from)
                    .map_err(ContractError::Other)
            }
        }
    };
}

/// What the admin did about members and posts. Every kind of box but the files holds this.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Moderation {
    pub bans: BTreeMap<Id, BanRecord>,
    /// Hidden posts.
    pub hidden: BTreeMap<Id, TombstoneRecordV2>,
}

impl Moderation {
    pub fn from_ban(ban: BanRecord) -> Self {
        Self {
            bans: [(ban.key, ban)].into(),
            ..Self::default()
        }
    }

    pub fn from_hidden(post: TombstoneRecordV2) -> Self {
        Self {
            hidden: [(post.post_id, post)].into(),
            ..Self::default()
        }
    }

    /// A member is also out when their issuer is, unless that ban keeps them.
    pub fn is_banned(&self, issuer: &Id, member: &Id) -> bool {
        let issuer = self.bans.get(issuer);
        self.bans.contains_key(member) || issuer.is_some_and(|ban| !ban.keep.contains(member))
    }

    pub fn is_hidden(&self, post: &Id) -> bool {
        self.hidden.contains_key(post)
    }

    /// Adds votes that passed `check`. Those that are banned go first: a member can have two
    /// issuers, and a vote through the banned one must not take the place of the other.
    pub fn add_votes<K: Ord>(
        &self,
        held: &mut BTreeMap<K, VoteRecord>,
        mut new: BTreeMap<K, VoteRecord>,
    ) {
        for votes in [&mut *held, &mut new] {
            votes.retain(|_, v| !self.is_banned(&v.issuer, &v.voter));
        }
        for (key, vote) in new {
            keep(held, key, vote, VoteRecord::rank);
        }
    }

    pub fn retain(&mut self, wanted: Wanted) {
        retain(&mut self.bans, wanted);
        retain(&mut self.hidden, wanted);
    }

    pub fn check(&self, admin: &Admin) -> Result<(), String> {
        for (key, ban) in &self.bans {
            filed(ban.key == *key)?;
            ban.verify(admin)?;
        }
        for (post, record) in &self.hidden {
            filed(record.post_id == *post)?;
            record.verify(admin)?;
        }
        Ok(())
    }

    pub fn add(&mut self, new: Self) {
        for (key, ban) in new.bans {
            keep(&mut self.bans, key, ban, |b| b.timestamp);
        }
        for (post, record) in new.hidden {
            keep(&mut self.hidden, post, record, |t| t.timestamp);
        }
    }
}
