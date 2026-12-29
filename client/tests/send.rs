//! Tests of writing posts, and of why a thread leaves one out.

use freechan_client::*;
use freechan_common::{v2::*, Admin};
use freechan_thread_shard::{ThreadShardState, MAX_REPLIES_PER_AUTHOR};
use freechan_tools::{ban, close, public, testing::*};

fn draft() -> Draft {
    Draft {
        nickname: " some_name ".into(),
        title: " A title ".into(),
        tags: vec!["books".into()],
        text: "Some text".into(),
        attachment: None,
    }
}

fn at(thread: u8, post: u8) -> PostRef {
    PostRef {
        post_id: Id::new([post; 32]),
        thread_id: Id::new([thread; 32]),
    }
}

#[test]
fn a_draft_becomes_a_post_that_every_contract_takes() {
    let admin = Admin::new(&public(&admin()));
    let by = member(10);
    let post = by.write(draft().body(&by.pass(), None, &[], 5).unwrap());
    post.verify(&admin).unwrap();
    assert!(post.is_op());
    assert_eq!(post.body.nickname.as_deref(), Some("some_name"));
    assert_eq!(post.body.title.as_deref(), Some("A title"));
    assert_eq!(
        (post.body.timestamp, post.body.author),
        (5, member(10).id())
    );

    // A reply has no title and no tags. Quoting a post twice names it once.
    let written = Draft {
        nickname: String::new(),
        text: ">>abababab\n>>cdcdcdcd >>abababab >>12345678".into(),
        ..draft()
    };
    let known = [at(1, 0xab), at(2, 0xcd), at(1, 0xef)];
    let thread = Some(Id::new([1; 32]));
    let reply = by.write(written.body(&by.pass(), thread, &known, 5).unwrap());
    reply.verify(&admin).unwrap();
    assert_eq!((&reply.body.title, reply.body.tags.len()), (&None, 0));
    assert_eq!(reply.body.nickname, None);
    assert_eq!(reply.body.post_refs, [at(1, 0xab), at(2, 0xcd)]);
}

#[test]
fn a_draft_says_what_is_wrong_with_it() {
    let many = |n: u8| (0..n).map(|i| at(1, i)).collect::<Vec<_>>();
    let quotes = many(11)
        .into_iter()
        .map(|p| format!(">>{} ", short(&p.post_id)));
    let tags = (0..=MAX_TAGS_V2).map(|i| format!("tag{i}")).collect();
    type Change = Box<dyn FnOnce(&mut Draft)>;
    let quotes: String = quotes.collect();
    let changes: [(&str, Change); 8] = [
        ("A name has", Box::new(|d| d.nickname = "Big".into())),
        ("needs a title", Box::new(|d| d.title = "  ".into())),
        ("title is too long", Box::new(|d| d.title = "x".repeat(257))),
        ("at least one tag", Box::new(|d| d.tags.clear())),
        ("at most 8 tags", Box::new(move |d| d.tags = tags)),
        ("Write something", Box::new(|d| d.text = " \n".into())),
        (
            "The limit is 16384",
            Box::new(|d| d.text = "x".repeat(16_385)),
        ),
        ("at most 10 others", Box::new(move |d| d.text = quotes)),
    ];
    for (why, change) in changes {
        let mut wrong = draft();
        change(&mut wrong);
        let said = wrong.body(&member(10).pass(), None, &many(11), 5);
        let said = said.unwrap_err();
        assert!(said.contains(why), "{said}");
    }
}

#[test]
fn a_post_that_was_left_out_gets_a_reason() {
    let (alice, bob) = (member(10), member(11));
    let op = first_post(&alice, "first", 1, &["books"]);
    let thread = op.post_id();
    let new = reply(&bob, thread, "new", 5);
    let mut held = ThreadShardState {
        op: Some(op.clone()),
        ..Default::default()
    };
    let why = |held: &ThreadShardState| left_out(held, &new).unwrap_or_default();
    assert_eq!(left_out(&held, &op), None);
    assert!(why(&held).contains("did not take the post"));

    let mut full = held.clone();
    for i in 0..499u16 {
        let mut id = Id::new([0; 32]);
        id[..2].copy_from_slice(&i.to_le_bytes());
        full.replies.insert(id, reply(&alice, thread, "old", 1));
    }
    assert!(why(&full).contains("full"));
    for i in 0..MAX_REPLIES_PER_AUTHOR {
        let mut id = Id::new([1; 32]);
        id[0] = i as u8;
        full.replies.insert(id, reply(&bob, thread, "old", 1));
    }
    assert!(why(&full).contains("100 replies"));

    let mut closed = held.clone();
    closed.closed = Some(close(&admin(), &thread, 1, &[]));
    assert!(why(&closed).contains("closed"));
    let record = ban(&admin(), bob.id(), 1, "spam");
    closed.moderation.bans.insert(bob.id(), record);
    assert!(why(&closed).contains("banned"));

    held.replies.insert(new.post_id(), new.clone());
    assert_eq!(left_out(&held, &new), None);
}
