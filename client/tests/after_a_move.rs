//! Reading and sending after a move.

mod node;

use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{ban, tag_list, testing::*};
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

#[tokio::test]
async fn a_login_finds_the_last_name_on_the_front_page() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    let mut name = async |by| nickname(&mut n, &new_board(), code2, member(by).id()).await;
    assert_eq!(name(2).await, Ok(Some("alice".into())));
    assert_eq!(name(3).await, Ok(None));
}

#[tokio::test]
async fn it_does_so_too_when_a_stranger_made_an_empty_front_page() {
    let (server, _s) = node().await;
    old(&server).await;
    let mut n = Node::connect(&server).await.unwrap();
    let nothing = IndexState::default();
    deliver(&mut n, &new_board(), &code2, &List::Front, &nothing)
        .await
        .unwrap();
    let name = nickname(&mut n, &new_board(), code2, member(2).id()).await;
    assert_eq!(name, Ok(Some("alice".into())));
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

#[tokio::test]
async fn freenet_does_not_look_for_the_box_of_a_new_thread() {
    let (server, _s, known) = node_with_delegates().await;
    let (op, answer) = old(&server).await;
    // For the front page and the page of the tag, which this board did not have.
    assert_eq!(known.lock().unwrap().searches, 2);
    // Sent again, it takes nothing away.
    let mut n = Node::connect(&server).await.unwrap();
    send(&mut n, &old_board(), code1, &op).await.unwrap();
    let thread = n.read(old_board().thread(op.post_id()).id()).await.unwrap();
    let thread: ThreadShardState = thread.unwrap();
    assert!(thread.op == Some(op) && thread.replies.contains_key(&answer.post_id()));
}
