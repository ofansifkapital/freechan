//! What the delegate does for whom. A browser test shows that Freenet runs it.

use ed25519_dalek::SigningKey;
use freechan_common::{ssh, Id};
use freechan_delegate::*;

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
        Ask::Export,
        Ask::Forget,
    ];
    for ask in all {
        assert!(is_refused(decide(false, Some(skeletonkey(7)), ask.clone())));
        assert!(is_refused(decide(false, None, ask)));
    }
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
    assert!(decide(true, held(), Ask::Export) == Act::AskMember);
    assert!(is_refused(decide(true, None, Ask::Export)));
    let yes = b"Show my key";
    assert!(answered(true, true, held(), yes) == Say::Key(skeletonkey(7)));
    for (ours, asked, held, answer) in [
        (false, true, held(), &yes[..]),
        (true, false, held(), yes),
        (true, true, None, yes),
        (true, true, held(), b"No"),
        (true, true, held(), b""),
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
