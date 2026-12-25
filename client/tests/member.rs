//! Tests of names, and of reading a SkeletonKey.

use ed25519_dalek::SigningKey;
use freechan_client::{name, Board, Member};
use freechan_tools::{admit, certify, public};
use std::collections::BTreeSet;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn board(admin: u8) -> Board {
    Board {
        name: String::new(),
        motto: String::new(),
        tag: "test".into(),
        admin: public(&key(admin)),
        issuer: certify(&key(admin), &key(admin + 1), 0),
        index_code: String::new(),
        thread_code: String::new(),
    }
}

fn member() -> Member {
    Member {
        key: key(9),
        credential: admit(&key(2), &key(9), 0),
    }
}

/// If this fails, everyone gets a new name.
#[test]
fn names_never_change() {
    assert_eq!(
        [1, 2, 3].map(|k| name(&[k; 32])),
        ["skazothoth-d4a9", "raugechin-bf9f", "nyaghegnaa-3780"]
    );
}

#[test]
fn names_are_easy_to_read_and_differ() {
    let names: Vec<_> = (0..2000u16)
        .map(|n| name(&std::array::from_fn(|i| n.to_le_bytes()[i % 2])))
        .collect();
    for name in &names {
        let (word, tail) = name.split_once('-').unwrap();
        assert!((6..=20).contains(&word.len()), "{name}");
        assert!(word.bytes().all(|b| b.is_ascii_lowercase()), "{name}");
        assert_eq!(tail.len(), 4, "{name}");
        assert!(!word.contains("sik") && !word.contains("nig"), "{name}");
    }
    let words: BTreeSet<_> = names.iter().map(|n| n.split('-').next()).collect();
    assert!(words.len() > 1995, "only {} different words", words.len());
    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
}

#[test]
fn an_exported_key_can_be_imported() {
    let text = member().to_string();
    assert!(Member::read(&text, &board(1)).is_ok_and(|m| m == member()));
    let mailed = format!("Hello!\r\n\r\n{}\r\nBye", text.replace('\n', "  \r\n\r\n"));
    assert!(Member::read(&mailed, &board(1)).is_ok_and(|m| m == member()));
}

#[test]
fn a_wrong_key_is_refused_with_a_reason() {
    let text = member().to_string();
    let error = |text: &str, admin| Member::read(text, &board(admin)).err().unwrap();
    assert!(error(&text, 5).contains("for another board"));
    assert!(error("", 1).contains("not a complete"));
    assert!(error(&text[..text.len() - 10], 1).contains("not a complete"));
    assert!(error(&text.replace("Seed: ", "Sed: "), 1).contains("missing"));
    assert!(error(&text.replace("Seed: ", "Seed: x"), 1).contains("damaged"));
    assert!(error(&text.replace("Amount: 0", "Amount: 5"), 1).contains("damaged"));
    // The secret of one member with the proof of another.
    let mut mixed = member();
    mixed.key = key(8);
    let mixed = mixed.to_string();
    assert!(error(&mixed, 1).contains("damaged"));
    // No message may repeat the secret.
    let secret = text.lines().find_map(|l| l.strip_prefix("Seed: ")).unwrap();
    for bad in [
        text.replace("Amount: 0", "Amount: 5"),
        text.replace("Seed: ", "Seed: x"),
    ] {
        assert!(!error(&bad, 1).contains(secret));
    }
}
