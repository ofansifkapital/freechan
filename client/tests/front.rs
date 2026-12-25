//! Tests of what the front page shows.

use ed25519_dalek::Signature;
use freechan_client::{ago, front_page, posts, Id};
use freechan_common::v2::{NoticeAction, PostNotice, TombstoneNotice};
use freechan_index::{IndexState, ThreadDescriptor, ThreadEntry};

fn nobody() -> Signature {
    Signature::from_bytes(&[0; 64])
}

fn note(thread: u8, post: u8, ts: i64) -> PostNotice {
    PostNotice {
        thread_id: [thread; 32],
        reply_post_id: [post; 32],
        author: [0; 32],
        ts,
        action: if thread == post {
            NoticeAction::Op
        } else {
            NoticeAction::Reply
        },
        preview: format!("post {post}"),
        signature: nobody(),
    }
}

/// A thread is as old as its first note, which has the same number.
fn index(threads: &[&[PostNotice]], tags: &[&str]) -> IndexState {
    let mut index = IndexState {
        tags: tags.iter().map(|t| t.to_string()).collect(),
        ..Default::default()
    };
    for (i, notes) in threads.iter().enumerate() {
        let thread_id = notes[0].thread_id;
        let tags = vec![tags[i % tags.len()].to_string()];
        index.threads.insert(
            thread_id,
            ThreadEntry {
                thread_id,
                title: String::new(),
                tags: tags.clone(),
                excerpt: String::new(),
                thumb: None,
                thumb_hash: None,
                reply_count: 0,
                last_activity: 0,
            },
        );
        index.registry.push(ThreadDescriptor {
            thread_id,
            title: String::new(),
            tags,
            thumb: None,
            thumb_hash: None,
        });
        index.notices.insert(thread_id, notes.to_vec());
    }
    index
}

fn hide(index: &mut IndexState, post: u8) {
    let post_id: Id = [post; 32];
    index.tombstoned.insert(
        post_id,
        TombstoneNotice {
            post_id,
            thread_id: post_id,
            reason: String::new(),
            signature: nobody(),
        },
    );
}

fn order(index: &IndexState) -> Vec<u8> {
    let page = front_page(index);
    page.threads.iter().map(|t| t.thread[0]).collect()
}

#[test]
fn the_thread_with_the_newest_post_comes_first() {
    let old_with_a_new_reply = [note(1, 1, 10), note(1, 11, 40)];
    let index = index(
        &[&[note(2, 2, 20)], &old_with_a_new_reply, &[note(3, 3, 30)]],
        &["a"],
    );
    assert_eq!(order(&index), [1, 3, 2]);
}

#[test]
fn it_shows_the_two_newest_replies_and_counts_every_post() {
    let notes = [
        note(1, 14, 40),
        note(1, 12, 20),
        note(1, 1, 10),
        note(1, 13, 30),
    ];
    let page = front_page(&index(&[&notes], &["a"]));
    let thread = &page.threads[0];
    let shown: Vec<_> = thread
        .newest
        .iter()
        .map(|l| (l.post[0], l.posted))
        .collect();
    assert_eq!(shown, [(13, 30), (14, 40)]);
    assert_eq!((thread.posts, thread.posted), (4, 10));
}

#[test]
fn hidden_posts_are_neither_shown_nor_counted() {
    let notes = [note(1, 1, 10), note(1, 11, 20), note(1, 12, 90)];
    let mut index = index(&[&notes, &[note(2, 2, 50)], &[note(3, 3, 60)]], &["a"]);
    hide(&mut index, 12);
    hide(&mut index, 3);
    assert_eq!(order(&index), [2, 1]);
    let page = front_page(&index);
    assert_eq!(page.threads[1].posts, 2);
    assert_eq!(page.threads[1].newest.len(), 1);
    assert_eq!(page.tags, [("a".to_string(), 2)]);
}

#[test]
fn the_largest_tag_comes_first_and_empty_ones_stay() {
    let mut index = index(
        &[
            &[note(1, 1, 1)],
            &[note(2, 2, 2)],
            &[note(3, 3, 3)],
            &[note(4, 4, 4)],
        ],
        &["few", "many", "many", "empty"],
    );
    index.tags = vec!["empty".into(), "few".into(), "many".into(), "none".into()];
    let tags = front_page(&index).tags;
    let tags: Vec<_> = tags.iter().map(|(t, n)| (t.as_str(), *n)).collect();
    assert_eq!(tags, [("many", 2), ("empty", 1), ("few", 1), ("none", 0)]);
}

#[test]
fn ages_and_counts_are_short() {
    assert_eq!([posts(1), posts(2)], ["1 post", "2 posts"]);
    let day = 86400;
    for (past, text) in [
        (-5, "just now"),
        (59, "just now"),
        (60, "1m ago"),
        (3599, "59m ago"),
        (7200, "2h ago"),
        (29 * day, "29d ago"),
        (30 * day, "1mo ago"),
        (364 * day, "12mo ago"),
        (365 * day, "1y ago"),
    ] {
        assert_eq!(ago(1000, 1000 + past), text);
    }
}
