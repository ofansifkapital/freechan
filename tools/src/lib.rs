//! Making keys, and sending boxes to Freenet.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use ed25519_dalek::{Signer, SigningKey};
use freechan_client::Node;
use freechan_common::v2::pack;
use freechan_common::{v2::MediaCommitments, IssuerCert, SkeletonKeyCredential};
use freenet_stdlib::client_api::{ContractRequest, ContractResponse, HostResponse};
use freenet_stdlib::prelude::*;
use serde::Serialize;
use std::sync::Arc;

pub fn new_key() -> SigningKey {
    SigningKey::generate(&mut rand_core::OsRng)
}

pub fn public(key: &SigningKey) -> [u8; 32] {
    key.verifying_key().to_bytes()
}

fn sign(key: &SigningKey, body: &str) -> String {
    B64.encode(key.sign(body.as_bytes()).to_bytes())
}

/// The admin certifies the issuer.
pub fn certify(admin: &SigningKey, issuer: &SigningKey, now: i64) -> IssuerCert {
    let issuer = B64.encode(public(issuer));
    let body = format!("Version: 1\nIssuer: {issuer}\nEpoch: 0\nTimestamp: {now}\n");
    IssuerCert {
        signature_b64: sign(admin, &body),
        body,
    }
}

/// The issuer admits a member.
pub fn admit(issuer: &SigningKey, member: &SigningKey, now: i64) -> SkeletonKeyCredential {
    let author = B64.encode(public(member));
    let body = format!("Version: 1\nAuthor: {author}\nAmount: 0\nTimestamp: {now}\n");
    SkeletonKeyCredential {
        signature_b64: sign(issuer, &body),
        body,
    }
}

/// Runs the rules of a contract here, on a new box and these changes.
pub fn apply<C: ContractInterface>(
    params: &impl Serialize,
    changes: Vec<Vec<u8>>,
) -> Result<Vec<u8>, String> {
    let changes = changes
        .into_iter()
        .map(|c| UpdateData::Delta(StateDelta::from(c)));
    C::update_state(
        Parameters::from(pack(params)),
        State::from(vec![]),
        changes.collect(),
    )
    .map_err(|e| e.to_string())?
    .new_state
    .map(|s| s.into_bytes())
    .ok_or("the contract needs another one first".into())
}

/// Packs an image as its contract wants it: the settings and the contents.
pub fn pack_image(image: &[u8]) -> std::io::Result<(Vec<u8>, Vec<u8>)> {
    let mut header = tar::Header::new_ustar();
    header.set_size(image.len() as u64);
    header.set_mode(0o644);
    let mut tar = tar::Builder::new(xz2::write::XzEncoder::new(Vec::new(), 6));
    tar.append_data(&mut header, "image.avif", image)?;
    let packed = tar.into_inner()?.finish()?;
    let mut state = 1u64.to_be_bytes().to_vec();
    state.push(b'0');
    state.extend((packed.len() as u64).to_be_bytes());
    state.extend(&packed);
    Ok((blake3::hash(&packed).as_bytes().to_vec(), state))
}

/// What a post says about its image.
pub fn commitments(image: &[u8], address: &ContractKey) -> MediaCommitments {
    MediaCommitments {
        media_key: address.as_bytes().try_into().expect("32 bytes"),
        image_hash: *blake3::hash(image).as_bytes(),
    }
}

pub fn contract(code: &[u8], params: Vec<u8>) -> WrappedContract {
    WrappedContract::new(
        Arc::new(ContractCode::from(code.to_vec())),
        Parameters::from(params),
    )
}

/// Makes a box, and waits until the node has it.
pub async fn put(node: &mut Node, box_: WrappedContract, state: Vec<u8>) -> Result<(), String> {
    let address = *box_.key();
    node.send(ContractRequest::Put {
        contract: ContractContainer::from(ContractWasmAPIVersion::V1(box_)),
        state: WrappedState::new(state),
        related_contracts: RelatedContracts::default(),
        subscribe: false,
        blocking_subscribe: false,
    })
    .await?;
    loop {
        if let HostResponse::ContractResponse(ContractResponse::PutResponse { key }) =
            node.receive().await?
        {
            if key == address {
                return Ok(());
            }
        }
    }
}
