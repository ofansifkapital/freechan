//! Changing the bytes that are signed breaks every record that exists. If a test here fails,
//! the old posts, votes and bans are no longer valid.

use ed25519_dalek::Signature;
use freechan_common::v2::*;
use freechan_common::SkeletonKeyCredential;

fn hash(bytes: Vec<u8>) -> String {
    blake3::hash(&bytes).to_hex()[..16].to_string()
}

fn unsigned() -> Signature {
    Signature::from_bytes(&[0; 64])
}

fn no_credential() -> SkeletonKeyCredential {
    SkeletonKeyCredential {
        body: String::new(),
        signature_b64: String::new(),
    }
}

#[test]
fn post() {
    let full = SigningBodyV2 {
        thread_id: None,
        author: [1; 32],
        timestamp: 2,
        content: "content".into(),
        title: Some("title".into()),
        tags: vec!["a".into(), "b".into()],
        media: Some(MediaCommitments {
            media_key: [3; 32],
            image_hash: [4; 32],
        }),
        post_refs: vec![PostRef {
            post_id: [5; 32],
            thread_id: [6; 32],
        }],
    };
    let plain = SigningBodyV2 {
        thread_id: Some([7; 32]),
        title: None,
        tags: vec![],
        media: None,
        post_refs: vec![],
        ..full.clone()
    };
    let long = SigningBodyV2 {
        content: "x".repeat(300),
        ..plain.clone()
    };
    assert_eq!(
        [full, plain, long].map(|p| hash(p.signing_bytes())),
        ["c9ab10cbc11727c3", "831b321b0561a084", "fc6d74b25fc8f21e"]
    );
}

#[test]
fn vote() {
    let vote = |target| VoteRecord {
        voter: [1; 32],
        target,
        approve: true,
        ts: 2,
        signature: unsigned(),
        credential: no_credential(),
    };
    let post = vote(VoteTarget::Post([3; 32]));
    let author = vote(VoteTarget::Author([3; 32]));
    assert_eq!(hash(post.signing_bytes()), "41bf00d1ce3db082");
    assert_eq!(hash(author.signing_bytes()), "73972a3415cd0e1e");
}

#[test]
fn what_the_admin_signs() {
    let ban = BanRecord {
        author: [1; 32],
        timestamp: 2,
        reason: "reason".into(),
        signature: unsigned(),
    };
    assert_eq!(hash(ban.signing_bytes()), "806e903e8dd74d07");
    let hidden = TombstoneRecordV2 {
        post_id: [1; 32],
        timestamp: 2,
        reason: "reason".into(),
        signature: unsigned(),
    };
    assert_eq!(hash(hidden.signing_bytes()), "d8312952e11befdb");
    let close = CloseRecord {
        kept: [[1; 32], [2; 32]].into(),
        timestamp: 3,
        signature: unsigned(),
    };
    assert_eq!(hash(close.signing_bytes(&[4; 32])), "508d0b8650ae5313");
    let tags = TagList {
        tags: ["a".into(), "b".into()].into(),
        timestamp: 3,
        signature: unsigned(),
    };
    assert_eq!(hash(tags.signing_bytes()), "fdf1a376199f1b9d");
}
