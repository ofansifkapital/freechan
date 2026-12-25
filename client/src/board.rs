//! What a client must know about a board to find its boxes.

use freechan_common::IssuerCert;
use freechan_index::IndexParams;
use freechan_thread_shard::ThreadShardParams;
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
    /// Hash of the program of the front page and the tag pages, in base58.
    pub index_code: String,
    /// Hash of the program of the threads, in base58.
    pub thread_code: String,
}

impl Board {
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json)
            .map_err(|e| format!("cannot read the settings of the board: {e}"))
    }

    pub fn index_params(&self, tag: Option<&str>) -> IndexParams {
        IndexParams {
            admin_pubkey: self.admin,
            genesis_issuer_cert: self.issuer.clone(),
            board_tag: self.tag.clone(),
            tag: tag.map(Into::into),
        }
    }

    pub fn thread_params(&self, thread_id: Id) -> ThreadShardParams {
        ThreadShardParams {
            admin_pubkey: self.admin,
            genesis_issuer_cert: self.issuer.clone(),
            thread_id,
            board_tag: self.tag.clone(),
            name_registry: None,
        }
    }

    pub fn front_page(&self) -> ContractKey {
        address(&self.index_code, &self.index_params(None))
    }

    pub fn thread(&self, id: Id) -> ContractKey {
        address(&self.thread_code, &self.thread_params(id))
    }
}

/// How settings and contents are written.
pub fn cbor(value: &impl Serialize) -> Vec<u8> {
    let mut bytes = Vec::new();
    ciborium::into_writer(value, &mut bytes).expect("writing to memory cannot fail");
    bytes
}

fn address(code: &str, params: &impl Serialize) -> ContractKey {
    ContractKey::from_params(code, Parameters::from(cbor(params)))
        .expect("the hash of a program is base58")
}
