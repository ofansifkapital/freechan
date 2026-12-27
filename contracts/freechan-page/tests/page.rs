//! Tests of the box of the webUI, through what Freenet calls.

use freechan_page::*;
use freechan_tools::{public, testing::key, Signs};
use freenet_stdlib::prelude::*;

fn page(by: u8, version: u32, archive: &str) -> Vec<u8> {
    let sign = |bytes: &[u8]| key(by).sign_bytes(bytes);
    let page = Page::sign(version, archive.into(), sign);
    page.unwrap().to_bytes()
}

fn settings() -> Parameters<'static> {
    Parameters::from(public(&key(1)).to_vec())
}

fn valid(page: &[u8]) -> bool {
    let state = State::from(page.to_vec());
    WebUi::validate_state(settings(), state, RelatedContracts::default()).is_ok()
}

fn update(held: &[u8], new: UpdateData<'static>) -> Option<Vec<u8>> {
    let new = WebUi::update_state(settings(), State::from(held.to_vec()), vec![new]);
    Some(new.ok()?.unwrap_valid().as_ref().to_vec())
}

/// As a change and as a whole copy, which must be the same.
fn receive(held: &[u8], new: &[u8]) -> Option<Vec<u8>> {
    let change = update(held, UpdateData::Delta(new.to_vec().into()));
    assert_eq!(change, update(held, UpdateData::State(new.to_vec().into())));
    change
}

fn needs(theirs: &[u8], ours: &[u8]) -> Vec<u8> {
    let state = |page: &[u8]| State::from(page.to_vec());
    let known = WebUi::summarize_state(settings(), state(theirs)).unwrap();
    let missing = WebUi::get_state_delta(settings(), state(ours), known);
    missing.unwrap().as_ref().to_vec()
}

#[test]
fn only_the_page_key_can_replace_the_webui() {
    let honest = page(1, 5, "webui");
    assert!(valid(&honest) && valid(&[]));
    assert_eq!(receive(&[], &honest), Some(honest.clone()));

    let stranger = page(2, 6, "webui");
    let mut other_archive = honest.clone();
    *other_archive.last_mut().unwrap() ^= 1;
    let padded = [&honest[..], &[0]].concat();
    // The version is in the first part, after the names of the fields.
    let at = honest.windows(8).position(|w| w == b"\x67version").unwrap() + 8;
    let mut other_version = honest.clone();
    assert_eq!(other_version[at], 5);
    other_version[at] = 6;
    let cut = honest[..honest.len() - 1].to_vec();
    let long = [&[0xff; 8][..], &honest[8..]].concat();
    for forged in [
        stranger,
        other_archive,
        padded,
        other_version,
        cut,
        long,
        vec![0; 3],
    ] {
        assert!(!valid(&forged));
        assert_eq!(receive(&honest, &forged), None);
        assert_eq!(receive(&[], &forged), None);
    }
    // A post, for example, is signed for another purpose.
    let sign = |_: &[u8]| {
        let signed = freechan_common::ssh::envelope("freechan-post", b"\x05\0\0\0webui");
        key(1).sign_bytes(&signed)
    };
    assert!(!valid(
        &Page::sign(5, b"webui".to_vec(), sign).unwrap().to_bytes()
    ));
}

#[test]
fn the_highest_version_counts_and_copies_agree() {
    // The lowest byte of 256 is less than 5.
    let [old, new, other] = [(5, "z"), (256, "a"), (256, "b")].map(|(v, a)| page(1, v, a));
    assert_eq!(receive(&old, &new), Some(new.clone()));
    assert_eq!(receive(&new, &old), Some(new.clone()));
    assert_eq!(receive(&new, &new), Some(new.clone()));
    assert_eq!(receive(&new, &[]), Some(new.clone()));
    // Two of the same version: any choice is good, if every copy makes the same.
    let both = receive(&new, &other).unwrap();
    assert_eq!(receive(&other, &new), Some(both.clone()));
    assert!(both == new || both == other);

    assert_eq!(needs(&old, &new), new);
    assert_eq!(needs(&[], &new), new);
    assert!(needs(&new, &old).is_empty());
    assert!(needs(&new, &new).is_empty());
    assert!(needs(&new, &[]).is_empty());
    assert!(needs(&new, &other).is_empty() != needs(&other, &new).is_empty());
}
