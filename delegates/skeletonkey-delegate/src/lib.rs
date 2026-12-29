//! Keeps the SkeletonKey of one member in their own Freenet node, and signs with it. It obeys only
//! the webUI whose address is in its settings.
//!
//! Any change to the built file makes another delegate, which starts without the key.

use ed25519_dalek::{Signer, SigningKey};
use freechan_common::{ssh::envelope, v2::pack, Id, Sig};
use freenet_stdlib::prelude::*;
use serde::{Deserialize, Serialize};

/// What the webUI asks for, and about which member. Another tab may have logged in somebody else.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub enum Ask {
    Keep(SkeletonKey),
    /// Which member is logged in.
    Who,
    /// The delegate builds the envelope itself, so that it signs only what is for freechan.
    Sign {
        member: Id,
        namespace: String,
        message: Vec<u8>,
    },
    Export(Id),
    Forget(Id),
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub enum Say {
    Done,
    /// The certificate.
    Member(Option<Vec<u8>>),
    Signature(Sig),
    Key(SkeletonKey),
    /// For the member to read.
    Refused(String),
}

/// Has no `Debug`, so that the secret cannot end up in a message by accident.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct SkeletonKey {
    pub secret: Id,
    /// As OpenSSH writes it. The delegate does not read it.
    pub certificate: Vec<u8>,
}

impl SkeletonKey {
    fn member(&self) -> Id {
        let key = SigningKey::from_bytes(&self.secret);
        key.verifying_key().to_bytes().into()
    }
}

const NAME: &[u8] = b"skeletonkey";
const NAMESPACES: &str = "freechan-";
const YES: &str = "Show my key";
const NO: &str = "No";
/// It must also fit when a newer delegate needs the key from this one.
const QUESTION: &str =
    "freechan wants to read your SkeletonKey. Whoever gets it can write in your name for ever. \
    Say yes only if you just clicked \"Export ID\", or if freechan was just updated.";

/// What an answer needs the node for.
#[derive(PartialEq)]
pub enum Act {
    Say(Say),
    Keep(SkeletonKey),
    Forget,
    /// Freenet asks the member, above the page and out of its reach.
    AskMember(Id),
}

fn refuse(why: &str) -> Act {
    Act::Say(Say::Refused(why.into()))
}

/// `ours` is whether our webUI asks, and `held` is what was kept.
pub fn decide(ours: bool, held: Option<SkeletonKey>, ask: Ask) -> Act {
    if !ours {
        return refuse("This is not the page that this login belongs to.");
    }
    match (ask, held) {
        // That member may have no copy.
        (Ask::Keep(new), Some(held)) if new.secret != held.secret => {
            refuse("Another member is logged in. Log out first.")
        }
        (Ask::Keep(key), _) => Act::Keep(key),
        (Ask::Sign { member, .. } | Ask::Export(member) | Ask::Forget(member), Some(held))
            if held.member() != member =>
        {
            refuse("Somebody else is logged in now.")
        }
        (Ask::Forget(_), _) => Act::Forget,
        (Ask::Who, held) => Act::Say(Say::Member(held.map(|key| key.certificate))),
        (_, None) => refuse("You are logged out."),
        (Ask::Export(member), _) => Act::AskMember(member),
        (
            Ask::Sign {
                namespace, message, ..
            },
            Some(key),
        ) => {
            let key = SigningKey::from_bytes(&key.secret);
            if !namespace.starts_with(NAMESPACES) {
                refuse("This is not something that freechan signs.")
            } else {
                let signature = key.sign(&envelope(&namespace, &message));
                Act::Say(Say::Signature(signature.to_bytes().into()))
            }
        }
    }
}

/// After the question. `asked` is about whose key it was, or empty if there was none.
pub fn answered(ours: bool, asked: &[u8], held: Option<SkeletonKey>, answer: &[u8]) -> Say {
    match held {
        Some(key) if ours && key.member()[..] == *asked && answer == YES.as_bytes() => {
            Say::Key(key)
        }
        _ => Say::Refused("You did not say yes, so your SkeletonKey stays hidden.".into()),
    }
}

/// What to do with a message. `asked` is as in `answered`.
pub fn hear(
    settings: &[u8],
    origin: Option<&MessageOrigin>,
    held: Option<SkeletonKey>,
    asked: &[u8],
    message: InboundDelegateMsg,
) -> Result<Act, DelegateError> {
    let ours = matches!(origin, Some(MessageOrigin::WebApp(page)) if page.as_bytes() == settings);
    match message {
        InboundDelegateMsg::ApplicationMessage(message) => {
            let ask = ciborium::from_reader(&message.payload[..]);
            let ask = ask.map_err(|e| DelegateError::Deser(e.to_string()))?;
            Ok(decide(ours, held, ask))
        }
        InboundDelegateMsg::UserResponse(answer) => {
            let answer = answer.response.bytes();
            Ok(Act::Say(answered(ours, asked, held, answer)))
        }
        _ => Err(DelegateError::Other("this is not for me".into())),
    }
}

pub struct KeyHolder;

#[delegate]
impl DelegateInterface for KeyHolder {
    fn process(
        ctx: &mut DelegateCtx,
        settings: Parameters<'static>,
        origin: Option<MessageOrigin>,
        message: InboundDelegateMsg,
    ) -> Result<Vec<OutboundDelegateMsg>, DelegateError> {
        let held = ctx
            .get_secret(NAME)
            .and_then(|held| ciborium::from_reader(&held[..]).ok());
        let asked = ctx.read();
        if matches!(message, InboundDelegateMsg::UserResponse(_)) {
            ctx.clear();
        }
        let say = match hear(settings.as_ref(), origin.as_ref(), held, &asked, message)? {
            Act::Say(say) => say,
            Act::Keep(key) => {
                // Freenet keeps old versions of what is only replaced.
                ctx.remove_secret(NAME);
                match ctx.set_secret(NAME, &pack(&key)) {
                    true => Say::Done,
                    false => Say::Refused("Your Freenet node could not keep the key.".into()),
                }
            }
            Act::Forget => {
                ctx.remove_secret(NAME);
                match ctx.has_secret(NAME) {
                    false => Say::Done,
                    true => Say::Refused("Your Freenet node could not remove the key.".into()),
                }
            }
            Act::AskMember(member) => {
                ctx.write(&member[..]);
                let text = serde_json::Value::String(QUESTION.into());
                return Ok(vec![OutboundDelegateMsg::RequestUserInput(
                    UserInputRequest {
                        request_id: 1,
                        message: NotificationMessage::try_from(&text)
                            .map_err(|_| DelegateError::Other("the question is broken".into()))?,
                        responses: [NO, YES]
                            .map(|answer| ClientResponse::new(answer.into()))
                            .into(),
                    },
                )]);
            }
        };
        Ok(vec![ApplicationMessage::new(pack(&say)).into()])
    }
}
