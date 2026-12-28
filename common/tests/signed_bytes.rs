//! Changing the bytes that are signed breaks every record that exists. If a test here fails,
//! the old posts, votes and bans are no longer valid.

use freechan_common::{v2::*, *};

fn hash(bytes: Vec<u8>) -> String {
    blake3::hash(&bytes).to_hex()[..16].to_string()
}

fn id(byte: u8) -> Id {
    Id::new([byte; 32])
}

fn no_signature() -> Sig {
    Sig::new([0; 64])
}

#[test]
fn post() {
    let full = SigningBodyV2 {
        thread_id: None,
        issuer: id(8),
        author: id(1),
        nickname: Some("nickname".into()),
        timestamp: 2,
        content: "content".into(),
        title: Some("title".into()),
        tags: vec!["a".into(), "b".into()],
        attachment: Some(Attachment {
            file: File {
                address: id(3),
                name: "video.webm".into(),
                hash: id(4),
            },
            preview: Some(File {
                address: id(8),
                name: "preview.webp".into(),
                hash: id(9),
            }),
        }),
        post_refs: vec![PostRef {
            post_id: id(5),
            thread_id: id(6),
        }],
    };
    let plain = SigningBodyV2 {
        thread_id: Some(id(7)),
        title: None,
        tags: vec![],
        nickname: None,
        attachment: None,
        post_refs: vec![],
        ..full.clone()
    };
    let long = SigningBodyV2 {
        content: "x".repeat(300),
        ..plain.clone()
    };
    assert_eq!(
        [full, plain, long].map(|p| hash(p.signing_bytes())),
        ["303ae668dd415a18", "bab0af21e6e80752", "006e5050700ae24f"]
    );
}

fn ballot<L>(lines: [(Id, L); 2]) -> Ballot<L> {
    Ballot {
        issuer: id(8),
        voter: id(1),
        lines: lines.into(),
        ts: 2,
        signature: no_signature(),
        credential: Credential {
            approval: Approval {
                since: 0,
                signature: no_signature(),
            },
            certificate: Certificate {
                nonce: id(0),
                since: 0,
                signature: no_signature(),
            },
        },
    }
}

#[test]
fn ballots() {
    let votes = ballot([(id(3), true), (id(4), false)]);
    let opinions = ballot([(id(3), (5, 6)), (id(4), (7, 0))]);
    assert_eq!(
        [
            votes.signing_bytes(Some(&id(9))),
            opinions.signing_bytes(None)
        ]
        .map(hash),
        ["f052e58874566167", "a9672b358d286874"]
    );
    assert_eq!(
        [<bool as Line>::NAMESPACE, <Opinion as Line>::NAMESPACE],
        ["freechan-ballot", "freechan-opinions"]
    );
}

#[test]
fn what_the_admin_signs() {
    let ban = BanRecord {
        key: id(1),
        keep: [id(5), id(6)].into(),
        timestamp: 2,
        reason: "reason".into(),
        signature: no_signature(),
    };
    let hidden = TombstoneRecordV2 {
        post_id: id(1),
        timestamp: 2,
        reason: "reason".into(),
        signature: no_signature(),
    };
    let close = CloseRecord {
        thread_id: id(4),
        kept: [id(1), id(2)].into(),
        timestamp: 3,
        signature: no_signature(),
    };
    let tags = TagList {
        tags: ["a".into(), "b".into()].into(),
        timestamp: 3,
        signature: no_signature(),
    };
    let issuer = Issuer {
        key: id(1),
        approval: Approval {
            since: 2,
            signature: no_signature(),
        },
    };
    let signed = [
        ban.signing_bytes(),
        hidden.signing_bytes(),
        close.signing_bytes(),
        tags.signing_bytes(),
        issuer.signing_bytes(),
    ];
    assert_eq!(
        signed.map(hash),
        [
            "f8bd8789b6aab61a",
            "45a4052386634c81",
            "4de3f7fdb1769e83",
            "8d04200291172317",
            "1826a0cd3bec3218"
        ]
    );
}

#[test]
fn what_a_member_signs_around_a_post() {
    let credential = Credential {
        approval: Approval {
            since: 2,
            signature: Sig::new([3; 64]),
        },
        certificate: Certificate {
            nonce: id(4),
            since: 5,
            signature: Sig::new([6; 64]),
        },
    };
    let signed = on_board(&id(1), &credential, b"post");
    assert_eq!(hash(signed), "7afc0b4a812321cd");
}
