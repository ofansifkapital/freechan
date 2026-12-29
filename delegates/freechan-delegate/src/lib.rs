//! Keeps one box in the reader's own Freenet node, by subscribing to it, and holds a note for the
//! client that asked for it. It obeys only that client, and never reads the note.
//!
//! Any change to the built file makes another delegate, which knows nothing of what this one keeps.

use freenet_stdlib::prelude::*;

/// What a client asks for: one of these, and after `KEEP` the note.
pub const KEEP: u8 = b'k';
pub const READ: u8 = b'r';
/// Deletes the note. Freenet does not do it when it removes a delegate.
pub const FORGET: u8 = b'f';
/// Ends the subscription. Freenet 1.0.0 refuses that: there, only removing the delegate from outside the
/// browser ends it.
pub const LEAVE: u8 = b'l';

/// What it answers: one of these, and then the note, or why it failed.
pub const DONE: u8 = b'd';
pub const NOTE: u8 = b'n';
pub const NO_NOTE: u8 = b'-';
pub const FAILED: u8 = b'e';

/// The address of the box, and that of the webUI that may ask, or zeros for a program outside the
/// browser. `more` only tells two delegates for the same box apart.
pub fn settings(keeps: [u8; 32], owner: [u8; 32], more: &[u8]) -> Vec<u8> {
    [&keeps[..], &owner, more].concat()
}

const SECRET: &[u8] = b"note";

#[derive(Debug, PartialEq)]
pub enum Act {
    Keep { address: [u8; 32], note: Vec<u8> },
    Read,
    Forget,
    Leave { address: [u8; 32] },
    Say(Vec<u8>),
    Nothing,
}

fn failed(why: &str) -> Vec<u8> {
    [&[FAILED], why.as_bytes()].concat()
}

/// Passes on what the node answered.
fn said(result: Result<(), String>) -> Act {
    Act::Say(match result {
        Ok(()) => vec![DONE],
        Err(why) => failed(&why),
    })
}

/// What to do with a message.
pub fn hear(settings: &[u8], origin: Option<&MessageOrigin>, message: InboundDelegateMsg) -> Act {
    let parts = settings.split_first_chunk::<32>();
    let parts = parts.and_then(|(address, rest)| Some((*address, rest.first_chunk::<32>()?)));
    let Some((address, owner)) = parts else {
        return Act::Say(failed("the settings are too short"));
    };
    match message {
        InboundDelegateMsg::ApplicationMessage(message) => {
            let ours = match origin {
                Some(MessageOrigin::WebApp(page)) => page.as_bytes() == owner,
                None => *owner == [0; 32],
                _ => false,
            };
            match message.payload.split_first() {
                _ if !ours => Act::Say(failed("this is not the page that keeps this")),
                Some((&KEEP, note)) => Act::Keep {
                    address,
                    note: note.to_vec(),
                },
                Some((&READ, _)) => Act::Read,
                Some((&FORGET, _)) => Act::Forget,
                Some((&LEAVE, _)) => Act::Leave { address },
                _ => Act::Say(failed("this is not something that it does")),
            }
        }
        InboundDelegateMsg::SubscribeContractResponse(answer) => said(answer.result),
        InboundDelegateMsg::UnsubscribeContractResponse(answer) => said(answer.result),
        // The box has changed. The node has it, and that is all.
        _ => Act::Nothing,
    }
}

pub struct Keeper;

#[delegate]
impl DelegateInterface for Keeper {
    fn process(
        ctx: &mut DelegateCtx,
        settings: Parameters<'static>,
        origin: Option<MessageOrigin>,
        message: InboundDelegateMsg,
    ) -> Result<Vec<OutboundDelegateMsg>, DelegateError> {
        let say = match hear(settings.as_ref(), origin.as_ref(), message) {
            Act::Keep { address, note } => {
                // Freenet keeps old versions of what is only replaced.
                ctx.remove_secret(SECRET);
                if ctx.set_secret(SECRET, &note) {
                    let address = ContractInstanceId::new(address);
                    return Ok(vec![SubscribeContractRequest::new(address).into()]);
                }
                failed("your Freenet node could not store the note")
            }
            Act::Read => match ctx.get_secret(SECRET) {
                Some(note) => [&[NOTE], &note[..]].concat(),
                None => vec![NO_NOTE],
            },
            Act::Forget => {
                ctx.remove_secret(SECRET);
                match ctx.has_secret(SECRET) {
                    false => vec![DONE],
                    true => failed("your Freenet node could not remove the note"),
                }
            }
            Act::Leave { address } => {
                let address = ContractInstanceId::new(address);
                return Ok(vec![UnsubscribeContractRequest::new(address).into()]);
            }
            Act::Say(say) => say,
            Act::Nothing => return Ok(vec![]),
        };
        Ok(vec![ApplicationMessage::new(say).into()])
    }
}
