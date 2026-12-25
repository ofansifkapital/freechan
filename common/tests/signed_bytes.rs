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
        author_name: Some("name".into()),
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
        author_name: None,
        title: None,
        tags: vec![],
        media: None,
        post_refs: vec![],
        ..full.clone()
    };
    assert_eq!(hash(full.signing_bytes()), "424bf81da183af25");
    assert_eq!(hash(plain.signing_bytes()), "dd696ccfcd6a9d30");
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
fn quote() {
    let quote = QuoteAttestation {
        source_post_id: [1; 32],
        source_thread_id: [2; 32],
        target_post_id: [3; 32],
        author: [4; 32],
        timestamp: 5,
        signature: unsigned(),
        credential: no_credential(),
    };
    assert_eq!(hash(quote.signing_bytes()), "631bcbd9a258a349");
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
    let notice = TombstoneNotice {
        post_id: [1; 32],
        thread_id: [2; 32],
        reason: "reason".into(),
        signature: unsigned(),
    };
    assert_eq!(hash(notice.signing_bytes()), "d76b90a59228c1bb");
    let close = CloseRecord {
        kept: [[1; 32], [2; 32]].into(),
        timestamp: 3,
        signature: unsigned(),
    };
    assert_eq!(hash(close.signing_bytes(&[4; 32])), "508d0b8650ae5313");
}

#[test]
fn notes() {
    let mut thread = RegisterThread {
        thread_id: [1; 32],
        title: "title".into(),
        tags: vec!["a".into(), "b".into()],
        excerpt: "excerpt".into(),
        thumb: Some([2; 32]),
        thumb_hash: Some([3; 32]),
        author: [4; 32],
        ts: 5,
        signature: unsigned(),
    };
    assert_eq!(hash(thread.signing_bytes()), "210a3029cd597aed");
    thread.thumb_hash = None;
    assert_eq!(hash(thread.signing_bytes()), "7218f8ba7a8c7244");
    thread.thumb = None;
    assert_eq!(hash(thread.signing_bytes()), "38eef9cdf27ec006");
    let mut note = PostNotice {
        thread_id: [1; 32],
        reply_post_id: [2; 32],
        author: [3; 32],
        ts: 4,
        action: NoticeAction::Op,
        preview: "preview".into(),
        signature: unsigned(),
    };
    assert_eq!(hash(note.signing_bytes()), "6308c9c6e1316c70");
    note.action = NoticeAction::Reply;
    assert_eq!(hash(note.signing_bytes()), "e921907511de389c");
}
