//! Reading and sending after a move.

mod node;

use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{ban, hide, tag_list, testing::*};
use freechan_user_shard::UserShardState;
use node::*;

async fn code1(p: &'static str) -> Result<Vec<u8>, String> {
    Ok(code_of(p, "1"))
}

/// The old board: a thread, and a reply by member 2 who calls themselves "alice".
async fn old(server: &str) -> (PostV2, PostV2) {
    let mut n = Node::connect(server).await.unwrap();
    let front = IndexState {
        tags: Some(tag_list(&admin(), 1, &["books"])),
        ..Default::default()
    };
    deliver(&mut n, &old_board(), &code1, &List::Front, &front)
        .await
        .unwrap();
    let op = first_post(&member(1), "first", 1_798_000_000, &["books"]);
    send(&mut n, &old_board(), code1, &op).await.unwrap();
    let mut body = reply(&member(2), op.post_id(), "answer", 1_798_000_001).body;
    body.nickname = Some("alice".into());
    let answer = member(2).write(body);
    send(&mut n, &old_board(), code1, &answer).await.unwrap();
    assert_eq!(
        nickname(&mut n, &old_board(), code1, member(2).id())
            .await
            .unwrap(),
        Some("alice".into())
    );
    (op, answer)
}

async fn profile(n: &mut Node) -> Option<UserShardState> {
    n.read(new_board().profile(member(2).id()).id())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_login_carries_the_profile() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    assert_eq!(
        nickname(&mut n, &new_board(), code2, member(2).id())
            .await
            .unwrap(),
        Some("alice".into())
    );
    assert_eq!(profile(&mut n).await.unwrap().notes.len(), 1);
}

#[tokio::test]
async fn it_does_so_too_after_the_admin_hid_a_post() {
    let (server, _s) = node().await;
    let (op, _) = old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    // As `change_profile` of freechan-admin does it: `hide` of one other post of this member.
    let other = reply(&member(2), op.post_id(), "bad", 5);
    let record = UserShardState::from_change(DeltaPayload::Tombstone(hide(
        &admin(),
        other.post_id(),
        3,
        "x",
    )))
    .unwrap();
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &ProfileBox(member(2).id()),
        &record,
    )
    .await
    .unwrap();
    let name = nickname(&mut n, &new_board(), code2, member(2).id())
        .await
        .unwrap();
    assert_eq!(name, Some("alice".into()));
}

#[tokio::test]
async fn it_does_so_too_when_a_stranger_made_an_empty_profile() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &ProfileBox(member(2).id()),
        &UserShardState::default(),
    )
    .await
    .unwrap();
    let name = nickname(&mut n, &new_board(), code2, member(2).id())
        .await
        .unwrap();
    assert_eq!(name, Some("alice".into()));
}

#[tokio::test]
async fn a_reply_arrives_when_a_stranger_made_an_empty_thread_box() {
    let (server, _s) = node().await;
    let (op, _) = old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    let place = ThreadBox(op.post_id());
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &place,
        &ThreadShardState::default(),
    )
    .await
    .unwrap();
    let post = reply(&member(2), op.post_id(), "new", 1_798_000_009);
    send(&mut n, &new_board(), code2, &post).await.unwrap();
}

#[tokio::test]
async fn a_first_post_arrives_when_a_stranger_made_an_empty_front_page() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    deliver(
        &mut n,
        &new_board(),
        &code2,
        &List::Front,
        &IndexState::default(),
    )
    .await
    .unwrap();
    let post = first_post(&member(2), "new", 1_798_000_009, &["books"]);
    send(&mut n, &new_board(), code2, &post).await.unwrap();
}

#[tokio::test]
async fn an_empty_box_from_a_move_in_between_does_not_hide_the_older_one() {
    let (server, _s) = node().await;
    let (op, _) = old(&server).await;
    let (n, middle) = (&mut Node::connect(&server).await.unwrap(), new_board());
    let place = ThreadBox(op.post_id());
    deliver(n, &middle, &code2, &place, &Default::default())
        .await
        .unwrap();
    deliver(n, &middle, &code2, &List::Front, &Default::default())
        .await
        .unwrap();
    let board = Board {
        contracts: contracts("3"),
        earlier: vec![contracts("2"), contracts("1")],
        ..board()
    };
    let code3 = async |program| Ok(code_of(program, "3"));
    let post = reply(&member(2), op.post_id(), "new", 1_798_000_009);
    send(n, &board, code3, &post).await.unwrap();
}

/// Freenet refuses a new box with anything that would not stay in it.
#[tokio::test]
async fn a_reply_makes_the_page_of_a_tag_although_the_author_of_the_thread_is_banned() {
    let (server, _s) = node().await;
    let (op, answer) = old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    let banned = ban(&admin(), member(1).id(), 2, "x");
    let banned = IndexState::from_change(DeltaPayload::Ban(banned)).unwrap();
    deliver(&mut n, &new_board(), &code2, &List::Front, &banned)
        .await
        .unwrap();
    let post = reply(&member(2), op.post_id(), "more", 1_798_000_009);
    send(&mut n, &new_board(), code2, &post).await.unwrap();
    let books = new_board().list(&List::Tag("books".into()));
    let books: Option<IndexState> = n.read(books.id()).await.unwrap();
    let notes = books.unwrap().notes;
    assert!(notes.contains_key(&op.post_id()) && notes.contains_key(&post.post_id()));
    assert!(!notes.contains_key(&answer.post_id()), "only what was sent");
}
