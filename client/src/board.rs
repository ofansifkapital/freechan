//! What a client must know about a board to find its boxes.

use crate::List;
use freechan_common::{v2::pack, Issuer};
use freechan_index::{IndexParams, Page};
use freechan_reputation::ReputationParams;
use freechan_thread_shard::ThreadShardParams;
use freechan_user_shard::UserShardParams;
use freenet_stdlib::prelude::{ContractKey, Parameters};
use serde::{Deserialize, Serialize};

pub use freechan_common::Id;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Board {
    /// Shown as the heading.
    pub name: String,
    /// Shown at the bottom of every page.
    pub motto: String,
    pub tag: String,
    /// The public key of the admin, which names the board.
    pub admin: Id,
    /// When the board began, in seconds. The archive starts with this month.
    pub began: i64,
    /// Who may admit members. A box does not need to know: each post proves it.
    pub issuers: Vec<Issuer>,
    pub contracts: Contracts,
    /// Those that the board had before, the newest first. What nobody has opened since a move is
    /// still in their boxes.
    pub earlier: Vec<Contracts>,
}

/// Which contracts a board uses: the hash of each built file, in base58.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Contracts {
    /// Of the front page, the tag pages and the archive.
    pub index: String,
    pub thread: String,
    pub profile: String,
    /// `None` before boards had this box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reputation: Option<String>,
}

impl Board {
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json)
            .map_err(|e| format!("cannot read the settings of the board: {e}"))
    }

    /// The board as it was before each move, the newest first. Only the addresses differ.
    pub fn before(&self) -> impl Iterator<Item = Self> + '_ {
        self.earlier.iter().map(|contracts| Self {
            contracts: contracts.clone(),
            earlier: vec![],
            ..self.clone()
        })
    }

    pub fn index_params(&self, page: Page) -> IndexParams {
        IndexParams {
            admin_pubkey: self.admin,
            board_tag: self.tag.clone(),
            page,
        }
    }

    pub fn thread_params(&self, thread_id: Id) -> ThreadShardParams {
        ThreadShardParams {
            admin_pubkey: self.admin,
            thread_id,
            board_tag: self.tag.clone(),
        }
    }

    pub fn profile_params(&self, member: Id) -> UserShardParams {
        UserShardParams {
            admin_pubkey: self.admin,
            board_tag: self.tag.clone(),
            member,
        }
    }

    pub fn reputation_params(&self) -> ReputationParams {
        ReputationParams {
            admin_pubkey: self.admin,
            board_tag: self.tag.clone(),
        }
    }

    pub fn list(&self, list: &List) -> ContractKey {
        address(&self.contracts.index, &self.index_params(list.page()))
    }

    pub fn profile(&self, member: Id) -> ContractKey {
        address(&self.contracts.profile, &self.profile_params(member))
    }

    pub fn thread(&self, id: Id) -> ContractKey {
        address(&self.contracts.thread, &self.thread_params(id))
    }
}

pub fn address(code: &str, params: &impl Serialize) -> ContractKey {
    ContractKey::from_params(code, Parameters::from(pack(params)))
        .expect("the hash of a program is base58")
}
