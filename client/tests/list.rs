//! Tests of what the lists of threads show.

use freechan_client::*;
use freechan_common::v2::{Contents, DeltaPayload, Note, PostRef, SigningBodyV2};
use freechan_index::IndexState;
use freechan_tools::{tag_list, testing::*};

fn thread(name: &str, timestamp: i64, tags: &[&str]) -> Note {
    first_post(&member(10), name, timestamp, tags).note()
}

fn answer(thread: &Note, text: &str, timestamp: i64) -> Note {
    reply(&member(11), thread.post_id(), text, timestamp).note()
}

/// The page of a board with these notes and tags.
fn page(notes: &[&Note], tags: &[&str], now: i64) -> Listing {
    let mut index = IndexState::default();
    let notes = notes.iter().map(|n| DeltaPayload::Note((*n).clone()));
    for change in notes.chain([DeltaPayload::Tags(tag_list(&admin(), 1, tags))]) {
        index.add(IndexState::from_change(change).unwrap());
    }
    listing(&index, now)
}

fn order(page: &Listing) -> Vec<&str> {
    page.threads.iter().map(|t| &t.excerpt[..]).collect()
}

#[test]
fn the_thread_with_the_newest_post_comes_first() {
    let [a, b, c] = [("a", 10), ("b", 20), ("c", 30)].map(|(n, ts)| thread(n, ts, &["x"]));
    let reply = answer(&a, "new", 40);
    let page = page(&[&b, &a, &reply, &c], &["x"], 1000);
    assert_eq!(order(&page), ["a", "c", "b"]);
}

#[test]
fn it_shows_the_two_newest_replies_and_counts_every_post() {
    let first = thread("a", 10, &["x"]);
    let replies = [40, 20, 30].map(|ts| answer(&first, &format!("{ts}"), ts));
    let [a, b, c] = &replies;
    let page = page(&[&first, a, b, c], &["x"], 1000);
    let row = &page.threads[0];
    let shown: Vec<_> = row.newest.iter().map(|l| (&l.text[..], l.posted)).collect();
    assert_eq!(shown, [("30", 30), ("40", 40)]);
    assert_eq!(
        (row.posts, row.posted, &row.title[..]),
        (Some(4), 10, "title")
    );
}

#[test]
fn a_quoted_number_is_short_in_a_list_and_stays_long_in_the_post() {
    let first = thread("one", 100, &["books"]);
    let id = first.post_id();
    let (long, brief) = (hex(&id[..8]), short(&id));
    let post = |said: &str, post_refs| {
        let body = SigningBodyV2 {
            thread_id: Some(id),
            post_refs,
            ..text(said, 200)
        };
        member(11).write(body)
    };
    let known = vec![PostRef {
        post_id: id,
        thread_id: id,
    }];
    // The last number names no post, so it is only text.
    let said = format!(">>{long}\nRight.  https://example.org/>>{long} >>0123456789abcdef");
    let reply = post(&said, known);
    let shown = page(&[&first, &reply.note()], &["books"], 1000);
    let expected = format!(">>{brief}\nRight.  https://example.org/>>{brief} >>0123456789abcdef");
    assert_eq!(shown.threads[0].newest[0].text, expected);
    assert_eq!(reply.body.content, said);
}

#[test]
fn only_the_tags_of_the_admin_count_and_the_largest_comes_first() {
    let notes = [
        thread("a", 1, &["few", "spam"]),
        thread("b", 2, &["many"]),
        thread("c", 3, &["many"]),
        thread("d", 4, &["also-few"]),
    ];
    let notes = notes.each_ref();
    let page = page(&notes, &["empty", "few", "many", "also-few"], 1000);
    let tags: Vec<_> = page.tags.iter().map(|(t, n)| (&t[..], *n)).collect();
    let expected = [("many", 2), ("also-few", 1), ("few", 1), ("empty", 0)];
    assert_eq!(tags, expected);
    assert_eq!(
        known(&page.threads.last().unwrap().tags, &page.tags),
        ["few"]
    );
}

/// Dates come from the authors, who can lie.
#[test]
fn a_date_in_the_future_does_not_hold_a_thread_at_the_top() {
    let now = 1_000_000;
    let honest = thread("honest", now - 10, &["x"]);
    let fast_clock = thread("fast clock", now + 60, &["x"]);
    let liar = thread("liar", i64::MAX, &["x"]);
    let old = thread("old", 5, &["x"]);
    let reply = answer(&old, "liar", now + 4000);
    let page = page(&[&honest, &fast_clock, &liar, &old, &reply], &["x"], now);
    assert_eq!(order(&page), ["fast clock", "honest", "old", "liar"]);
    // It is not shown as very old either.
    assert_eq!([0, 3].map(|i| page.threads[i].posted), [now, now]);
    assert_eq!(page.threads[2].newest[0].posted, now);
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

#[test]
fn a_day_is_in_utc() {
    // 1 January 2027, 00:00.
    let new_year = 1_798_761_600;
    assert_eq!(day(new_year - 1).as_deref(), Some("2026-12-31"));
    assert_eq!(day(new_year).as_deref(), Some("2027-01-01"));
    // Dates come from the authors, who can lie.
    assert_eq!(day(i64::MAX), None);
}
