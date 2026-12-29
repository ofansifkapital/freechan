//! Staying logged in: `skeletonkey-delegate` keeps the SkeletonKey in the member's own node, and signs.

use crate::{Board, Member, Node, Pass, Signer};
use freechan_common::{v2::pack, Id, Sig};
use skeletonkey_delegate::{Ask, Say, SkeletonKey};
use freenet_stdlib::prelude::*;

const ODD: &str = "Your Freenet node gave an answer that makes no sense here.";

/// The delegate of one webUI on one node.
#[derive(Clone)]
pub struct KeyHolder {
    server: String,
    delegate: Delegate<'static>,
}

impl KeyHolder {
    /// `code` is the built delegate, and `page` the box of the webUI, which alone it obeys.
    pub fn new(server: String, code: Vec<u8>, page: &ContractInstanceId) -> Self {
        let settings = Parameters::from(page.as_bytes().to_vec());
        let delegate = Delegate::from((&DelegateCode::from(code), &settings)).into_owned();
        Self { server, delegate }
    }

    async fn ask(&self, ask: Ask) -> Result<Say, String> {
        let mut node = Node::connect(&self.server).await?;
        self.ask_on(&mut node, ask).await
    }

    async fn ask_on(&self, node: &mut Node, ask: Ask) -> Result<Say, String> {
        let Some(said) = node.tell_delegate(&self.delegate, pack(&ask)).await? else {
            // Nobody has logged in on this node.
            return match ask {
                Ask::Who | Ask::Forget(_) => Ok(Say::Member(None)),
                _ => Err("You are logged out.".into()),
            };
        };
        match ciborium::from_reader(&said[..]).map_err(|_| ODD)? {
            Say::Refused(why) => Err(why),
            say => Ok(say),
        }
    }

    /// Logs in. The key stays in the node until `forget`.
    pub async fn keep(&self, member: &Member) -> Result<(), String> {
        let mut node = Node::connect(&self.server).await?;
        node.add_delegate(&self.delegate).await?;
        let key = SkeletonKey {
            secret: member.key.to_bytes().into(),
            certificate: member.pass().certificate(),
        };
        self.ask_on(&mut node, Ask::Keep(key)).await.map(drop)
    }

    /// The member that is logged in.
    pub async fn who(&self, board: &Board) -> Result<Option<Pass>, String> {
        match self.ask(Ask::Who).await? {
            Say::Member(None) => Ok(None),
            // The board may have dropped the issuer. The member then needs a new certificate.
            Say::Member(Some(certificate)) => Ok(Pass::read(&certificate, board).ok()),
            _ => Err(ODD.into()),
        }
    }

    /// The whole key. Freenet asks the member first, and waits for 60 s.
    pub async fn export(&self, member: Id, board: &Board) -> Result<Member, String> {
        match self.ask(Ask::Export(member)).await? {
            Say::Key(key) => Member::new(&key.secret, Pass::read(&key.certificate, board)?),
            _ => Err(ODD.into()),
        }
    }

    pub async fn forget(&self, member: Id) -> Result<(), String> {
        self.ask(Ask::Forget(member)).await.map(drop)
    }
}

/// A member whose key is in the delegate.
#[derive(Clone)]
pub struct LoggedIn {
    pub pass: Pass,
    pub holder: KeyHolder,
}

impl Signer for LoggedIn {
    fn pass(&self) -> Pass {
        self.pass.clone()
    }

    async fn sign_bytes(&self, namespace: &str, message: Vec<u8>) -> Result<Sig, String> {
        let ask = Ask::Sign {
            member: self.pass.member,
            namespace: namespace.into(),
            message,
        };
        match self.holder.ask(ask).await? {
            Say::Signature(signature) => Ok(signature),
            _ => Err(ODD.into()),
        }
    }
}
