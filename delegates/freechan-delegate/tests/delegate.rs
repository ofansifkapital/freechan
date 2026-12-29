//! What the delegate does for whom. A browser test shows that Freenet runs it.

use freechan_delegate::*;
use freenet_stdlib::prelude::*;

const BOX: [u8; 32] = [1; 32];
const PAGE: [u8; 32] = [2; 32];

fn page(address: [u8; 32]) -> Option<MessageOrigin> {
    Some(MessageOrigin::WebApp(ContractInstanceId::new(address)))
}

fn ask(owner: [u8; 32], origin: Option<MessageOrigin>, message: &[u8]) -> Act {
    let message = ApplicationMessage::new(message.to_vec()).into();
    hear(&settings(BOX, owner, b"more"), origin.as_ref(), message).unwrap()
}

fn is_refused(act: Act) -> bool {
    matches!(act, Act::Say(say) if say[0] == FAILED)
}

#[test]
fn it_does_what_its_owner_asks() {
    for (owner, origin) in [(PAGE, page(PAGE)), ([0; 32], None)] {
        let ask = |message: &[u8]| ask(owner, origin.clone(), message);
        let address = BOX;
        for (was, note) in [("", ""), ("", "new"), ("old", ""), ("old", "new")] {
            let (was, note) = (was.as_bytes().to_vec(), note.as_bytes().to_vec());
            let message = keep(&was, &note);
            assert_eq!(ask(&message), Act::Keep { address, was, note });
        }
        for broken in [
            &b"k"[..],
            b"k\0\0\0",
            b"k\x04\0\0\0old",
            b"k\xff\xff\xff\xffold",
        ] {
            assert!(is_refused(ask(broken)));
        }
        assert_eq!(ask(b"r"), Act::Read);
        let was = b"old".to_vec();
        assert_eq!(ask(b"fold"), Act::Forget { was });
        assert_eq!(ask(b"f"), Act::Forget { was: vec![] });
        assert_eq!(ask(b"l"), Act::Leave { address });
        assert!(is_refused(ask(b"x")));
        assert!(is_refused(ask(b"")));
    }
}

#[test]
fn it_tells_nobody_else_what_is_kept() {
    let delegate = DelegateKey::new([2; 32], CodeHash::new([0; 32]));
    let others = [
        page([3; 32]),
        page([0; 32]),
        Some(MessageOrigin::Delegate(delegate)),
    ];
    for message in [&keep(b"", b"note")[..], b"r", b"f", b"l"] {
        for origin in others.clone() {
            assert!(is_refused(ask(PAGE, origin, message)));
        }
        assert!(is_refused(ask(PAGE, None, message)));
        assert!(is_refused(ask([0; 32], page(PAGE), message)));
    }
}

#[test]
fn it_refuses_settings_that_are_too_short() {
    let whole = settings(BOX, PAGE, b"");
    let hear = |length| {
        let message = ApplicationMessage::new(vec![READ]).into();
        hear(&whole[..length], page(PAGE).as_ref(), message).unwrap()
    };
    assert_eq!(hear(64), Act::Read);
    for length in [0, 31, 32, 63] {
        assert!(is_refused(hear(length)));
    }
}

#[test]
fn it_passes_on_whether_the_node_keeps_the_box() {
    let hear = |result| {
        let answer = SubscribeContractResponse {
            contract_id: ContractInstanceId::new(BOX),
            result,
            context: DelegateContext::default(),
        };
        let message = InboundDelegateMsg::SubscribeContractResponse(answer);
        hear(&settings(BOX, PAGE, b""), None, message).unwrap()
    };
    assert_eq!(hear(Ok(())), Act::Say(vec![DONE]));
    assert_eq!(hear(Err("no".into())), Act::Say(b"eno".to_vec()));
}

#[test]
fn it_passes_on_whether_the_node_has_let_go_of_the_box() {
    let hear = |result| {
        let answer = UnsubscribeContractResponse {
            contract_id: ContractInstanceId::new(BOX),
            result,
            context: DelegateContext::default(),
        };
        let message = InboundDelegateMsg::UnsubscribeContractResponse(answer);
        hear(&settings(BOX, PAGE, b""), None, message).unwrap()
    };
    assert_eq!(hear(Ok(())), Act::Say(vec![DONE]));
    assert_eq!(hear(Err("no".into())), Act::Say(b"eno".to_vec()));
}

#[test]
fn it_says_nothing_when_the_box_changes() {
    let change = ContractNotification {
        contract_id: ContractInstanceId::new(BOX),
        new_state: WrappedState::new(vec![1]),
        context: DelegateContext::default(),
    };
    let message = InboundDelegateMsg::ContractNotification(change);
    assert_eq!(hear(&settings(BOX, PAGE, b""), None, message), None);
}
