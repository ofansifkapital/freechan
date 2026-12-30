//! Holds the webUI: a packed folder, which any Freenet node unpacks and shows as a website. The
//! settings are the public key that signs it, and a number. The highest version counts.
//!
//! The contract that comes with Freenet wants a signature of the whole folder, and an ssh-agent
//! refuses that much. Any change to this one would move the webUI to a new address.

use freechan_common::{ssh, v2::pack, Id, Sig};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};

const NAMESPACE: &str = "freechan-page";

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub about: About,
    /// A tar file, packed with xz.
    pub archive: Vec<u8>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct About {
    pub version: u32,
    pub signature: Sig,
}

/// The number changes nothing but the address, so one key can have an address that looks nice.
pub fn settings(key: &Id, number: u64) -> Vec<u8> {
    [&key[..], &number.to_le_bytes()].concat()
}

impl Page {
    /// `sign` signs these bytes, as an agent does.
    pub fn sign(
        version: u32,
        archive: Vec<u8>,
        sign: impl FnOnce(&[u8]) -> Result<Sig, String>,
    ) -> Result<Self, String> {
        let signature = sign(&signed(version, &archive))?;
        let about = About { version, signature };
        Ok(Self { about, archive })
    }

    /// Both parts with their lengths, as a node wants a website.
    pub fn to_bytes(&self) -> Vec<u8> {
        let part = |part: &[u8]| [&(part.len() as u64).to_be_bytes(), part].concat();
        [part(&pack(&self.about)), part(&self.archive)].concat()
    }

    /// `None` for the empty contents of a new box.
    fn read(bytes: &[u8]) -> Result<Option<Self>, String> {
        if bytes.is_empty() {
            return Ok(None);
        }
        let split = |bytes: &[u8]| {
            let (length, rest) = bytes.split_first_chunk::<8>()?;
            let (part, rest) =
                rest.split_at_checked(u64::from_be_bytes(*length).try_into().ok()?)?;
            Some((part.to_vec(), rest.to_vec()))
        };
        let read = || {
            let (about, rest) = split(bytes)?;
            let (archive, _) = split(&rest)?;
            let about = ciborium::from_reader(&about[..]).ok()?;
            Some(Self { about, archive })
        };
        let page = read().ok_or("this is not a webUI")?;
        // Nobody signed what else is there.
        match page.to_bytes() == bytes {
            true => Ok(Some(page)),
            false => Err("holds more than a webUI".into()),
        }
    }

    fn check(&self, settings: &[u8]) -> Result<(), String> {
        let key = match settings.split_first_chunk::<32>() {
            Some((key, number)) if number.len() == 8 => Id::new(*key),
            _ => return Err("the settings are not a key and a number".into()),
        };
        let signed = signed(self.about.version, &self.archive);
        ssh::check(&key, &signed, &self.about.signature)
    }
}

fn signed(version: u32, archive: &[u8]) -> Vec<u8> {
    ssh::envelope(NAMESPACE, &[&version.to_le_bytes(), archive].concat())
}

/// The higher one wins. Copies compare this too, to see whether they differ.
fn rank(page: &Option<Page>) -> Vec<u8> {
    let rank = |page: &Page| {
        let hash = ssh::envelope(NAMESPACE, &page.to_bytes());
        [&page.about.version.to_be_bytes()[..], &hash].concat()
    };
    page.as_ref().map(rank).unwrap_or_default()
}

pub struct WebUi;

// Only in the built contract: a program that links two of them can export one at most.
#[cfg_attr(
    all(target_family = "wasm", feature = "freenet-main-contract"),
    contract(update_validates)
)]
impl ContractInterface for WebUi {
    fn validate_state(
        settings: Parameters<'static>,
        state: State<'static>,
        _related: RelatedContracts<'static>,
    ) -> Result<ValidateResult, ContractError> {
        let page = Page::read(state.as_ref()).map_err(ContractError::Other)?;
        let checked = page.map_or(Ok(()), |page| page.check(settings.as_ref()));
        checked
            .map(|()| ValidateResult::Valid)
            .map_err(ContractError::Other)
    }

    fn update_state(
        settings: Parameters<'static>,
        state: State<'static>,
        data: Vec<UpdateData<'static>>,
    ) -> Result<UpdateModification<'static>, ContractError> {
        let mut held = Page::read(state.as_ref()).map_err(ContractError::Other)?;
        for update in &data {
            let new = match update {
                UpdateData::Delta(page) => page.as_ref(),
                UpdateData::State(page) => page.as_ref(),
                _ => return Err(ContractError::Other("an unknown update".into())),
            };
            let new = Page::read(new).map_err(ContractError::Other)?;
            if let Some(page) = &new {
                page.check(settings.as_ref())
                    .map_err(ContractError::Other)?;
            }
            if rank(&new) > rank(&held) {
                held = new;
            }
        }
        let bytes = held.map_or(vec![], |page| page.to_bytes());
        Ok(UpdateModification::valid(State::from(bytes)))
    }

    fn summarize_state(
        _settings: Parameters<'static>,
        state: State<'static>,
    ) -> Result<StateSummary<'static>, ContractError> {
        let page = Page::read(state.as_ref()).map_err(ContractError::Other)?;
        Ok(StateSummary::from(rank(&page)))
    }

    fn get_state_delta(
        _settings: Parameters<'static>,
        state: State<'static>,
        summary: StateSummary<'static>,
    ) -> Result<StateDelta<'static>, ContractError> {
        let page = Page::read(state.as_ref()).map_err(ContractError::Other)?;
        let newer = rank(&page)[..] > *summary.as_ref();
        let needed = if newer { state.into_bytes() } else { vec![] };
        Ok(StateDelta::from(needed))
    }
}
