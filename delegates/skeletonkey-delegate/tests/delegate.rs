//! What the delegate does for whom. A browser test shows that Freenet runs it.

use ed25519_dalek::SigningKey;
use freechan_common::{ssh, v2::pack, Id};
use freenet_stdlib::prelude::*;
use skeletonkey_delegate::*;

const NAMESPACE: &str = "freechan-post";

fn skeletonkey(seed: u8) -> SkeletonKey {
    SkeletonKey {
        secret: Id::new([seed; 32]),
        certificate: vec![seed; 9],
    }
}

fn member(seed: u8) -> Id {
    let key = SigningKey::from_bytes(&[seed; 32]);
    key.verifying_key().to_bytes().into()
}

fn sign(member: Id, namespace: &str) -> Ask {
    Ask::Sign {
        member,
        namespace: namespace.into(),
        message: b"text".to_vec(),
    }
}

fn is_refused(act: Act) -> bool {
    matches!(act, Act::Say(Say::Refused(_)))
}

#[test]
fn it_signs_as_openssh_does() {
    let Act::Say(Say::Signature(signature)) =
        decide(true, Some(skeletonkey(7)), sign(member(7), NAMESPACE))
    else {
        panic!("it did not sign");
    };
    let signed = ssh::envelope(NAMESPACE, b"text");
    assert_eq!(ssh::check(&member(7), &signed, &signature), Ok(()));
}

#[test]
fn it_does_nothing_for_another_page() {
    let all = [
        Ask::Keep(skeletonkey(8)),
        Ask::Who,
        sign(member(7), NAMESPACE),
        Ask::Export(member(7)),
        Ask::Forget(member(7)),
    ];
    for ask in all {
        assert!(is_refused(decide(false, Some(skeletonkey(7)), ask.clone())));
        assert!(is_refused(decide(false, None, ask)));
    }
}

#[test]
fn it_knows_our_page_only_by_what_freenet_says_about_it() {
    let page = |n| ContractInstanceId::new([n; 32]);
    let settings = page(1);
    let hear = |origin: Option<MessageOrigin>, asked: &[u8], message| {
        let held = Some(skeletonkey(7));
        hear(settings.as_bytes(), origin.as_ref(), held, asked, message).unwrap()
    };
    let who = || ApplicationMessage::new(pack(&Ask::Who)).into();
    let yes = || {
        InboundDelegateMsg::UserResponse(UserInputResponse {
            request_id: 1,
            response: ClientResponse::new(b"Show my key".to_vec()),
            context: DelegateContext::default(),
        })
    };
    let ours = || Some(MessageOrigin::WebApp(page(1)));
    assert!(!is_refused(hear(ours(), b"", who())));
    assert!(!is_refused(hear(ours(), &member(7)[..], yes())));
    // Nobody asked the member.
    assert!(is_refused(hear(ours(), b"", yes())));
    for other in [None, Some(MessageOrigin::WebApp(page(2)))] {
        assert!(is_refused(hear(other.clone(), b"", who())));
        assert!(is_refused(hear(other, &member(7)[..], yes())));
    }
}

#[test]
fn it_never_replaces_the_key_of_another_member() {
    let keep = |held| decide(true, held, Ask::Keep(skeletonkey(7)));
    assert!(keep(None) == Act::Keep(skeletonkey(7)));
    assert!(is_refused(keep(Some(skeletonkey(8)))));
    // The same member with a new certificate.
    let older = SkeletonKey {
        certificate: vec![1],
        ..skeletonkey(7)
    };
    assert!(keep(Some(older)) == Act::Keep(skeletonkey(7)));
}

#[test]
fn it_shows_and_removes_only_the_key_that_the_page_means() {
    let ask = |held, ask| decide(true, held, ask);
    for about in [Ask::Export, Ask::Forget] {
        assert!(is_refused(ask(Some(skeletonkey(7)), about(member(8)))));
        assert!(!is_refused(ask(Some(skeletonkey(7)), about(member(7)))));
    }
    // It is gone already.
    assert!(ask(None, Ask::Forget(member(7))) == Act::Forget);
}

#[test]
fn it_signs_only_for_the_member_that_the_page_means_and_only_for_freechan() {
    let held = || Some(skeletonkey(7));
    assert!(is_refused(decide(true, held(), sign(member(8), NAMESPACE))));
    assert!(is_refused(decide(true, held(), sign(member(7), "git"))));
    assert!(is_refused(decide(true, None, sign(member(7), NAMESPACE))));
}

#[test]
fn it_gives_the_key_away_only_after_a_yes_to_its_question() {
    let held = || Some(skeletonkey(7));
    assert!(decide(true, held(), Ask::Export(member(7))) == Act::AskMember(member(7)));
    assert!(is_refused(decide(true, None, Ask::Export(member(7)))));
    let yes = b"Show my key";
    let (mine, theirs) = (member(7), member(8));
    assert!(answered(true, &mine[..], held(), yes) == Say::Key(skeletonkey(7)));
    for (ours, asked, held, answer) in [
        (false, &mine[..], held(), &yes[..]),
        (true, b"", held(), yes),
        // Somebody else logged in meanwhile.
        (true, &theirs[..], held(), yes),
        (true, &mine[..], None, yes),
        (true, &mine[..], held(), b"No"),
        (true, &mine[..], held(), b""),
    ] {
        assert!(matches!(
            answered(ours, asked, held, answer),
            Say::Refused(_)
        ));
    }
}

#[test]
fn it_says_who_is_logged_in_without_the_secret() {
    let who = |held| decide(true, held, Ask::Who);
    assert!(who(None) == Act::Say(Say::Member(None)));
    assert!(who(Some(skeletonkey(7))) == Act::Say(Say::Member(Some(vec![7; 9]))));
}
