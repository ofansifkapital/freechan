//! What a client must know about a board to find its boxes.

use crate::List;
use freechan_common::{v2::pack, IssuerCert};
use freechan_index::{IndexParams, Page};
use freechan_thread_shard::ThreadShardParams;
use freechan_user_shard::UserShardParams;
use freenet_stdlib::prelude::{ContractKey, Parameters};
use serde::{Deserialize, Serialize};

pub type Id = [u8; 32];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Board {
    /// Shown as the heading.
    pub name: String,
    /// Shown at the bottom of every page.
    pub motto: String,
    pub tag: String,
    pub admin: [u8; 32],
    pub issuer: IssuerCert,
    /// Hash of the program of the front page, the tag pages and the archive, in base58.
    pub index_code: String,
    /// Hash of the program of the threads, in base58.
    pub thread_code: String,
    /// Hash of the program of the profiles, in base58.
    pub profile_code: String,
}

impl Board {
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json)
            .map_err(|e| format!("cannot read the settings of the board: {e}"))
    }

    pub fn index_params(&self, page: Page) -> IndexParams {
        IndexParams {
            admin_pubkey: self.admin,
            genesis_issuer_cert: self.issuer.clone(),
            board_tag: self.tag.clone(),
            page,
        }
    }

    pub fn thread_params(&self, thread_id: Id) -> ThreadShardParams {
        ThreadShardParams {
            admin_pubkey: self.admin,
            genesis_issuer_cert: self.issuer.clone(),
            thread_id,
            board_tag: self.tag.clone(),
        }
    }

    pub fn profile_params(&self, member: Id) -> UserShardParams {
        UserShardParams {
            admin_pubkey: self.admin,
            genesis_issuer_cert: self.issuer.clone(),
            board_tag: self.tag.clone(),
            member,
        }
    }

    pub fn list(&self, list: &List) -> ContractKey {
        address(&self.index_code, &self.index_params(list.page()))
    }

    pub fn profile(&self, member: Id) -> ContractKey {
        address(&self.profile_code, &self.profile_params(member))
    }

    pub fn thread(&self, id: Id) -> ContractKey {
        address(&self.thread_code, &self.thread_params(id))
    }
}

fn address(code: &str, params: &impl Serialize) -> ContractKey {
    ContractKey::from_params(code, Parameters::from(pack(params)))
        .expect("the hash of a program is base58")
}
