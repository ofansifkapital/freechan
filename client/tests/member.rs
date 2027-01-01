//! Tests of names, and of reading a SkeletonKey.

use freechan_client::{name, public_text, Board, Id, Member};
use freechan_common::Issuer;
use freechan_tools::{agent::public_key, approve, public, testing::*};
use std::collections::BTreeSet;

#[test]
fn names_are_easy_to_read_and_differ_and_never_change() {
    let names: Vec<_> = (0..2000u16)
        .map(|n| name(&Id::new(std::array::from_fn(|i| n.to_le_bytes()[i % 2]))))
        .collect();
    for name in &names {
        let (word, tail) = name.split_once('.').unwrap();
        assert!((6..=20).contains(&word.len()), "{name}");
        assert!(word.bytes().all(|b| b.is_ascii_lowercase()), "{name}");
        assert_eq!(tail.len(), 6, "{name}");
        assert!(!word.contains("sik") && !word.contains("anal"), "{name}");
    }
    let words: BTreeSet<_> = names.iter().map(|n| n.split('.').next()).collect();
    assert!(words.len() > 1995, "only {} different words", words.len());
    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len());
    // If this fails, some members get another name.
    let hash = blake3::hash(names.concat().as_bytes());
    assert_eq!(hash.to_hex()[..16], *"eb4e32404b85744c");
}

fn read(text: &str) -> Result<Member, String> {
    Member::read(text, &board())
}

const FRAME: &str = "-----BEGIN SKELETONKEY CERTIFICATE-----\n";

#[test]
fn an_exported_key_can_be_imported() {
    let text = member(9).export();
    let end = format!(
        " {}\n-----END SKELETONKEY CERTIFICATE-----\n",
        name(&member(9).id())
    );
    assert!(text.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----\n"));
    assert!(text.contains(FRAME) && text.ends_with(&end));
    let good = |text: &str| read(text).is_ok_and(|m| m == member(9));
    assert!(good(&text));
    let mailed = text.replace('\n', "  \r\n\r\n");
    assert!(good(&format!("Hello!\r\n\r\n{mailed}\r\nBye")));
    assert!(good(
        &text
            .lines()
            .map(|line| format!("> {line}\n"))
            .collect::<String>()
    ));
    // Chat programs add characters that nobody sees.
    assert!(good(&text.replace("AAAA", "AA\u{200b}A\u{ad}A")));
    // The certificate can come first. After an older one, the last one counts.
    let (key, certificate) = text.split_at(text.find(FRAME).unwrap());
    assert!(good(&format!("{certificate}{key}")));
    let older = OPENSSH.split_once("KEY-----\nssh").unwrap().1;
    assert!(good(&format!("{key}ssh{older}{certificate}")));
    // Some mail programs cut long lines.
    let (key, certificate) = text.split_at(text.len() - 300);
    assert!(good(&format!("{key}\n{certificate}")));
}

/// By `ssh-keygen` of OpenSSH 10.0, from throwaway keys: a member with their certificate.
const OPENSSH: &str = "\
-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACDFcdxLF5fn6QS9eR/HlMTi174KLYnDFuS2eQN55+ig2QAAAJg1hSOpNYUj
qQAAAAtzc2gtZWQyNTUxOQAAACDFcdxLF5fn6QS9eR/HlMTi174KLYnDFuS2eQN55+ig2Q
AAAEDgZcWZEJr3loM3kfhNEQT5+dw7CWek3tWynKBrno5/TsVx3EsXl+fpBL15H8eUxOLX
vgoticMW5LZ5A3nn6KDZAAAAEG1lbWJlciBvZiBhIHRlc3QBAgMEBQ==
-----END OPENSSH PRIVATE KEY-----
ssh-ed25519-cert-v01@openssh.com AAAAIHNzaC1lZDI1NTE5LWNlcnQtdjAxQG9wZW5zc2guY29tAAAAIIQMokmEjSLT45fXtT8HNfXOGkrirzUsRskTfcncM6/7AAAAIMVx3EsXl+fpBL15H8eUxOLXvgoticMW5LZ5A3nn6KDZAAAAAAAAAAAAAAABAAAACGZyZWVjaGFuAAAACgAAAAZtZW1iZXIAAAAAazBVAP//////////AAAAAAAAAAAAAAAAAAAAMwAAAAtzc2gtZWQyNTUxOQAAACAqmJdZw9pId4lghdib3hHMOIVbVEWdLFvijjt/D6fuzwAAAFMAAAALc3NoLWVkMjU1MTkAAABA+24oEEu+H20lVoXxfmpRIbiJbd3ORNrOQNWXr/TIKDhk0Z29UiC82xFDOmyMBfHmRWlpVCRrqD/gZCdkij75Cw== member of a test
";
const MEMBER: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIMVx3EsXl+fpBL15H8eUxOLXvgoticMW5LZ5A3nn6KDZ member of a test";
const ISSUER: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAICqYl1nD2kh3iWCF2JveEcw4hVtURZ0sW+KOO38Pp+7P issuer of a test";
/// The same member, with a passphrase.
const LOCKED: &str = "\
-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABBSsV2sZD
73JvEFz1zxh7Q3AAAAGAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAIMVx3EsXl+fpBL15
H8eUxOLXvgoticMW5LZ5A3nn6KDZAAAAoN3UCkxOx0TV+Ic6RuA7xQRagOB9LpcRDy9JXI
/RPEMYx4jszYHe48KXyHmzOoC8KCiZO1oBph60WYrzijOYabwQPDRF1rBR+30PoPX+cAd/
5zfI4OOZQUjH3x2AoDd/9jSBoRsO5ysjrqoqX4m43Ze3O3dvcHC0GXQ6gNeN1tcu8qTzYw
1RA/xjt+hcyfQ+nu/8HKwjVoKQ0+PEah8/LDQ=
-----END OPENSSH PRIVATE KEY-----
";

#[test]
fn a_key_and_certificate_by_openssh_can_be_imported() {
    let issuers = vec![approve(&admin(), public_key(ISSUER).unwrap(), 0)];
    let board = Board { issuers, ..board() };
    let member = Member::read(OPENSSH, &board).unwrap();
    assert_eq!(member.id(), public_key(MEMBER).unwrap());
    // 27 December 2026.
    assert_eq!(member.credential.since(), 1_798_329_600);
    let again = Member::read(&member.export(), &board);
    assert!(again.is_ok_and(|again| again == member));
}

#[test]
fn a_wrong_key_is_refused_with_a_reason() {
    let text = member(9).export();
    let error = |text: &str| read(text).err().unwrap();
    assert!(error("").contains("not a complete"));
    assert!(error(&text[..200]).contains("not a complete"));
    assert!(error(OPENSSH).contains("for another board"));
    let (key, certificate) = text.split_at(text.find(FRAME).unwrap());
    // It says what to send to get one.
    let id = member(9).id();
    let line = public_text(&id, &name(&id));
    let missing = error(key);
    assert!(missing.contains("certificate is missing") && missing.contains(line.trim_end()));
    assert!(missing.contains("to the admin") && !missing.contains("/skellybot"));
    assert!(error(&format!("{key}{line}")).contains("certificate is missing"));
    // In a room, a bot reads the line.
    let room = Some("https://freenet.org/open#River/?room=Room".to_string());
    let with_room = Board { room, ..board() };
    let missing = Member::read(key, &with_room).err().unwrap();
    assert!(missing.contains("open https://freenet.org/open#River/?room=Room and send"));
    assert!(missing.ends_with(&format!(": /skellybot sign {}", line.trim_end())));
    assert!(error(&text[..key.len() + 200]).contains("damaged"));
    assert!(error(&text.replace("b3BlbnNz", "b3BlbnNx")).contains("secret part"));
    // One wrong letter anywhere never makes the key of somebody else.
    let start = key.find('\n').unwrap() + 1;
    for at in (start..key.find("-----END").unwrap()).filter(|at| key.as_bytes()[*at] != b'\n') {
        let other = if key[at..].starts_with('A') { "B" } else { "A" };
        let wrong = format!("{}{other}{}", &key[..at], &key[at + 1..]);
        let why = read(&wrong).err().unwrap_or_default();
        let right = why.contains("damaged") || why.contains(line.trim_end());
        assert!(right || why.contains("another kind"), "letter {at}: {why}");
    }
    assert!(error(&format!("{LOCKED}{certificate}")).contains("passphrase"));
    // The secret of one member with the certificate of another.
    let other = member(8).export();
    let (other, _) = other.split_at(key.len());
    assert!(error(&format!("{other}{certificate}")).contains("belongs to another key"));
    // An honest certificate with another day in it.
    let mut other_day = member(9);
    other_day.credential.certificate.since = 86400;
    assert!(error(&other_day.export()).contains("damaged"));
    // The page itself is wrong: the admin never approved this issuer.
    let mut forged = board();
    let approval = approve(&key_of(5), public(&issuer()), 0).approval;
    forged.issuers = vec![Issuer {
        approval,
        ..forged.issuers[0].clone()
    }];
    assert!(Member::read(&text, &forged).is_err());
}

fn key_of(seed: u8) -> ed25519_dalek::SigningKey {
    freechan_tools::testing::key(seed)
}
