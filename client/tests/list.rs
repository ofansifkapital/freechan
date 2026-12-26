//! Tests of what the lists of threads show.

use freechan_client::*;
use freechan_common::v2::{Contents, DeltaPayload, Note};
use freechan_index::{IndexState, Page};
use freechan_tools::{certify, public, tag_list, testing::*};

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
    listing(&List::Front, &index, now)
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
    assert_eq!((row.posts, row.posted, &row.title[..]), (4, 10, "title"));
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
fn each_thread_is_in_the_archive_of_its_month_in_utc() {
    let month = |time| Month::of(time).unwrap();
    // 1 January 2027, 00:00.
    let new_year = 1_798_761_600;
    assert_eq!(month(new_year - 1).to_string(), "2026-12");
    assert_eq!(month(new_year).to_string(), "2027-01");
    assert_eq!(
        List::Archive(month(new_year - 1)).page(),
        Page::Archive(new_year - 31 * 86400, new_year)
    );
    assert_eq!(day(new_year - 1).as_deref(), Some("2026-12-31"));
    assert_eq!(day(i64::MAX), None);
    // A leap year.
    let february = List::Archive(Month::read("2028-02").unwrap()).page();
    let Page::Archive(from, until) = february else {
        panic!("not the archive");
    };
    assert_eq!(until - from, 29 * 86400);
    for wrong in [
        "", "2026", "2026-13", "2026-00", "2026-1", "+2026-01", "99999-01", "1969-12",
    ] {
        assert_eq!(Month::read(wrong), None, "{wrong}");
    }
    // Dates come from the authors, who can lie.
    assert_eq!(
        [Month::of(i64::MIN), Month::of(i64::MAX), Month::of(-1)],
        [None; 3]
    );
}

#[test]
fn the_archive_starts_with_the_board() {
    let board = |start| Board {
        name: String::new(),
        motto: String::new(),
        tag: "test".into(),
        admin: public(&admin()),
        issuer: certify(&admin(), &issuer(), start),
        index_code: String::new(),
        thread_code: String::new(),
        profile_code: String::new(),
    };
    let months = |start, now| -> Vec<String> {
        let months = board(start).months(now);
        months.iter().map(ToString::to_string).collect()
    };
    let new_year = 1_798_761_600;
    let expected = ["2027-01", "2026-12", "2026-11"];
    assert_eq!(months(new_year - 32 * 86400, new_year), expected);
    assert_eq!(months(new_year, new_year), ["2027-01"]);
}
