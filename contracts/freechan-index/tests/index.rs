//! Tests of the front page and the tag pages.

use freechan_client::Member;
use freechan_common::{v2::*, Id};
use freechan_index::*;
use freechan_tools::{ban, ban_issuer, hide, tag_list, testing::*};
use DeltaPayload::{Ban, Tags, Tombstone};

type Box = TestBox<IndexParams>;

fn page(page: Page) -> Box {
    TestBox(IndexParams {
        admin_pubkey: freechan_tools::public(&admin()),
        board_tag: "test".into(),
        page,
    })
}

fn front() -> Box {
    page(Page::Front)
}

fn craft() -> Box {
    page(Page::Tag("craft".into()))
}

fn id(byte: u8) -> Id {
    Id::new([byte; 32])
}

fn alice() -> Member {
    member(10)
}
fn bob() -> Member {
    member(11)
}
fn carol() -> Member {
    member(12)
}

fn start(by: &Member, text: &str, timestamp: i64) -> Note {
    first_post(by, text, timestamp, &["craft", "books"]).note()
}

fn answer(by: &Member, thread: &Note, text: &str, timestamp: i64) -> Note {
    reply(by, thread.post_id(), text, timestamp).note()
}

fn file(name: &str) -> File {
    File {
        address: id(1),
        name: name.into(),
        hash: id(2),
    }
}

fn note(note: &Note) -> DeltaPayload {
    DeltaPayload::Note(note.clone())
}

fn banned(member: &Member, timestamp: i64) -> DeltaPayload {
    Ban(ban(&admin(), member.id(), timestamp, "spam"))
}

fn hidden(note: &Note) -> DeltaPayload {
    Tombstone(hide(&admin(), note.post_id(), 1, "spam"))
}

/// A thread by Alice with a reply by Bob, and an empty one by Carol.
fn board(p: &Box) -> (IndexState, [Note; 3]) {
    let thread = start(&alice(), "first", 100);
    let reply = answer(&bob(), &thread, "reply", 101);
    let other = start(&carol(), "other", 102);
    let notes = [thread, reply, other];
    let s = p.send_all(&IndexState::default(), notes.each_ref().map(note));
    assert_eq!(s.notes.len(), 3);
    (s, notes)
}

// ─── Forgeries ───────────────────────────────────────────────────────

#[test]
fn honest_records_are_accepted() {
    for p in [front(), craft()] {
        let (s, [thread, reply, _]) = board(&p);
        let mut records = vec![
            note(&start(&bob(), &"x".repeat(MAX_POST_TEXT), 1)),
            note(&answer(&carol(), &thread, "yes", 1)),
            banned(&member(20), 1),
            hidden(&reply),
        ];
        if p.0.page == Page::Front {
            records.push(Tags(tag_list(&admin(), 1, &["books", "craft"])));
        }
        for payload in records {
            let sent = p.send(&s, payload.clone());
            assert!(sent != s, "{payload:?}");
            assert!(sent == p.merge(&s, &sent), "{payload:?}");
            assert!(sent == p.send(&sent, payload), "sending twice changes it");
        }
    }
}

#[test]
fn forged_records_are_refused() {
    for p in [front(), craft()] {
        let (s, [thread, reply, _]) = board(&p);
        let (alice, bob) = (alice(), bob());

        // By somebody who never bought a key.
        for (why, by) in cheats() {
            p.refuses(&s, why, note(&start(&by, "never paid", 1)));
            p.refuses(&s, why, note(&answer(&by, &thread, "never paid", 1)));
        }

        // Every part of a note is signed.
        type Change<'a> = (&'a str, &'a dyn Fn(&mut Head));
        let changes: [Change; 10] = [
            ("issuer", &|h| h.issuer = id(3)),
            ("author", &|h| h.author = bob.id()),
            ("nickname", &|h| h.nickname = Some("changed".into())),
            ("date", &|h| h.timestamp += 1),
            ("title", &|h| h.title = Some("changed".into())),
            ("tags", &|h| h.tags.truncate(1)),
            ("attachment", &|h| {
                h.attachment = Some(Attachment {
                    file: file("image.avif"),
                    preview: None,
                })
            }),
            ("quotes", &|h| {
                h.post_refs.push(PostRef {
                    post_id: reply.post_id(),
                    thread_id: thread.post_id(),
                })
            }),
            ("start", &|h| h.start.push('!')),
            ("text", &|h| h.text_hash = id(0)),
        ];
        for (what, change) in changes {
            let mut x = start(&alice, "honest", 1);
            change(&mut x.head);
            p.refuses(&s, what, note(&x));
        }
        // A reply cannot move to another thread.
        let mut x = reply.clone();
        x.head.thread_id = Some(id(9));
        p.refuses(&s, "moved", note(&x));

        // Only the admin decides these.
        let x = ban(&bob.key, alice.id(), 1, "spam");
        p.refuses(&s, "banned by a member", Ban(x));
        let x = hide(&bob.key, thread.post_id(), 1, "spam");
        p.refuses(&s, "hidden by a member", Tombstone(x));
        let x = tag_list(&bob.key, 1, &["mine"]);
        p.refuses(&s, "tags by a member", Tags(x));
        let mut x = tag_list(&admin(), 1, &["books"]);
        x.tags.insert("mine".into());
        p.refuses(&s, "changed tags", Tags(x));

        // Not for a front page at all.
        let post = reply_with_text();
        assert!(p.try_send(&s, DeltaPayload::Post(post)).is_err());
    }
}

fn reply_with_text() -> PostV2 {
    reply(&bob(), id(1), "text", 1)
}

#[test]
fn a_note_keeps_to_the_limits_of_a_post() {
    let (p, by) = (front(), alice());
    let (s, _) = board(&p);
    let with = |tags: &[&str], title: Option<&str>| {
        let body = SigningBodyV2 {
            title: title.map(Into::into),
            ..first_post(&by, "text", 1, tags).body
        };
        note(&by.write(body).note())
    };
    assert!(p.send(&s, with(&["books"], Some("title"))) != s);
    let many: Vec<_> = (0..=MAX_TAGS_V2).map(|i| format!("tag{i}")).collect();
    let many: Vec<_> = many.iter().map(|t| &t[..]).collect();
    p.refuses(&s, "many tags", with(&many, Some("title")));
    p.refuses(&s, "no tag", with(&[], Some("title")));
    p.refuses(&s, "bad tag", with(&["Two Words"], Some("title")));
    p.refuses(&s, "no title", with(&["books"], None));
    p.refuses(&s, "empty title", with(&["books"], Some(" ")));
    let long = "x".repeat(MAX_TITLE_V2 + 1);
    p.refuses(&s, "long title", with(&["books"], Some(&long)));

    // The author signed this start, but it is longer than any honest one.
    let mut x = start(&by, "text", 1);
    x.head.start = "x".repeat(10_000);
    x.signature = by.sign(POST_NAMESPACE, &x.head.signing_bytes());
    p.refuses(&s, "long start", note(&x));
    let x = tag_list(&admin(), 1, &["Not a tag"]);
    p.refuses(&s, "bad tag of the admin", Tags(x));
}

#[test]
fn records_filed_in_the_wrong_place_are_refused() {
    let p = front();
    let (s, [thread, ..]) = board(&p);
    let mut bad = s.clone();
    bad.notes.insert(id(9), thread);
    p.refuses_copy(&s, "note", &bad);

    let craft = craft();
    let (s, _) = board(&craft);
    let elsewhere = first_post(&bob(), "no craft", 1, &["books"]).note();
    craft.refuses(&s, "thread with other tags", note(&elsewhere));
    let tags = Tags(tag_list(&admin(), 1, &["books"]));
    craft.refuses(&s, "tags on a tag page", tags);
}

#[test]
fn a_new_box_with_anything_that_is_not_allowed_is_refused() {
    let p = front();
    let (s, [thread, reply, _]) = board(&p);
    assert!(p.accepts(&s));
    assert!(!p.accepts(&slip_in(&s, banned(&bob(), 1))));
    assert!(!p.accepts(&slip_in(&s, hidden(&reply))));
    let mut stray = s.clone();
    stray.notes.remove(&thread.post_id());
    assert!(!p.accepts(&stray));
}

// ─── What stays ──────────────────────────────────────────────────────

#[test]
fn a_reply_needs_its_thread() {
    let p = front();
    let empty = IndexState::default();
    let thread = start(&alice(), "first", 100);
    let reply = answer(&bob(), &thread, "reply", 101);
    assert!(p.send(&empty, note(&reply)) == empty);
    let both = [&reply, &thread].map(|n| DeltaEnvelope { payload: note(n) }.encode());
    assert_eq!(
        p.receive(&empty, &[&both[0], &both[1]])
            .unwrap()
            .notes
            .len(),
        2
    );
}

#[test]
fn a_ban_removes_the_notes_of_a_member() {
    for p in [front(), craft()] {
        let (s, [thread, reply, other]) = board(&p);
        let after = p.send(&s, banned(&bob(), 9));
        assert!(!after.notes.contains_key(&reply.post_id()));
        assert_eq!(after.notes.len(), 2);
        for late in [note(&reply), note(&start(&bob(), "again", 200))] {
            assert!(p.send(&after, late) == after);
        }
        assert!(p.exchange(&after, &s) == after);

        // The thread of a banned member stays only because others have replies in it.
        let both = p.send_all(&s, [banned(&alice(), 9), banned(&carol(), 9)]);
        let left: Vec<_> = both.notes.keys().copied().collect();
        let mut expected = [thread.post_id(), reply.post_id()];
        expected.sort();
        assert_eq!(left, expected);
        assert!(!both.notes.contains_key(&other.post_id()));
        let nobody = p.send(&both, banned(&bob(), 9));
        assert!(nobody.notes.is_empty());
        p.exchange(&nobody, &s);
    }
}

/// Bob and Carol came through an issuer whose key was stolen. Only Bob was really admitted.
#[test]
fn a_banned_issuer_takes_everyone_along_but_those_who_were_really_admitted() {
    let stolen = key(77);
    let [bob, carol] = [11, 12].map(|seed| member_of(&stolen, seed));
    let ban = |keep: &[Id], ts| {
        let (admin, issuer) = (admin(), freechan_tools::public(&stolen));
        Ban(ban_issuer(&admin, issuer, keep, ts, "stolen"))
    };
    for p in [front(), craft(), page(Page::Archive(0, 1_000))] {
        let first = start(&alice(), "first", 100);
        let notes = [
            answer(&bob, &first, "really admitted", 101),
            answer(&carol, &first, "by the thief", 102),
            start(&bob, "really admitted", 103),
            start(&carol, "by the thief", 104),
        ];
        let s = p.send(&IndexState::default(), note(&first));
        let s = p.send_all(&s, notes.each_ref().map(note));
        assert_eq!(s.notes.len(), 5);
        let after = p.send(&s, ban(&[bob.id()], 1));
        let left: Vec<_> = after.notes.values().map(|n| &n.head.start[..]).collect();
        assert_eq!(left.len(), 3);
        assert!(!left.contains(&"by the thief"));
        assert!(p.send(&after, note(&notes[1])) == after);
        assert!(p.exchange(&after, &s) == after);
        // The list can be corrected, and an old copy does not undo that.
        let nobody = p.send(&s, ban(&[], 1));
        assert_eq!(nobody.notes.len(), 1);
        let corrected = p.send(&nobody, ban(&[bob.id()], 2));
        assert!(p.exchange(&corrected, &nobody) == corrected);
        assert_eq!(p.exchange(&corrected, &s).notes.len(), 3);
        // Another issuer can admit Carol again.
        let again = member(12);
        let sent = p.send(&after, note(&start(&again, "admitted again", 105)));
        assert_eq!(sent.notes.len(), 4);
        // Nobody can add a name to the list.
        let Ban(mut forged) = ban(&[bob.id()], 3) else {
            unreachable!()
        };
        forged.keep.insert(carol.id());
        p.refuses(&s, "changed list", Ban(forged));
    }
}

#[test]
fn a_hidden_post_leaves_no_note() {
    let p = front();
    let (s, [thread, reply, other]) = board(&p);
    let after = p.send(&s, hidden(&reply));
    assert_eq!(after.notes.len(), 2);
    assert!(p.send(&after, note(&reply)) == after);
    let after = p.send(&s, hidden(&thread));
    assert_eq!(
        after.notes.into_keys().collect::<Vec<_>>(),
        [other.post_id()]
    );
}

#[test]
fn the_newest_list_of_tags_counts() {
    let p = front();
    let empty = IndexState::default();
    let with = |ts, tags: &[&str]| p.send(&empty, Tags(tag_list(&admin(), ts, tags)));
    let tags = |s: IndexState| s.tags.unwrap().tags.into_iter().collect::<Vec<_>>();
    for (old, new) in [("a", "b"), ("b", "a")] {
        let both = p.exchange(&with(1, &[old]), &with(2, &[new]));
        assert_eq!(tags(both), [new]);
    }
    p.exchange(&with(1, &["a"]), &with(1, &["b"]));
}

// ─── Limits ──────────────────────────────────────────────────────────

/// Files threads without sending each one, which would be slow.
fn fill(s: &mut IndexState, by: &Member, count: usize, timestamp: i64) {
    for i in 0..count {
        let n = start(by, &format!("filler {i}"), timestamp);
        s.notes.insert(n.post_id(), n);
    }
}

#[test]
fn one_member_cannot_push_out_everything() {
    let p = front();
    let (s, _) = board(&p);
    let mut flood = IndexState::default();
    fill(&mut flood, &member(67), MAX_NOTES_PER_MEMBER + 5, i64::MAX);
    let after = p.merge(&s, &flood);
    assert_eq!(after.notes.len(), MAX_NOTES_PER_MEMBER + 3);
    assert!(s.notes.keys().all(|id| after.notes.contains_key(id)));
}

#[test]
fn a_full_page_keeps_the_newest_notes() {
    let p = front();
    let mut s = IndexState::default();
    // The oldest note of all, whose thread still gets replies.
    let old = start(&alice(), "old thread", 1);
    s.notes.insert(old.post_id(), old.clone());
    for i in 0..10 {
        let count = MAX_NOTES_PER_MEMBER - usize::from(i == 9);
        fill(&mut s, &member(20 + i), count, 100);
    }
    assert_eq!(s.notes.len(), MAX_NOTES);
    let alone = start(&bob(), "newer thread", 200);
    let ours = p.send(&s, note(&alone));
    assert_eq!(ours.notes.len(), MAX_NOTES);
    assert!(!ours.notes.contains_key(&old.post_id()));
    // With a new reply, the old thread stays, one over the limit.
    let theirs = p.send(&s, note(&answer(&bob(), &old, "new reply", 201)));
    assert!(theirs.notes.contains_key(&old.post_id()));
    assert_eq!(theirs.notes.len(), MAX_NOTES + 1);
    let both = p.exchange(&ours, &theirs);
    assert!(both.notes.contains_key(&old.post_id()));
    assert_eq!(both.notes.len(), MAX_NOTES + 1);
}

/// Limits applied in another order would leave room, and old copies would fill it again.
#[test]
fn a_member_over_the_limit_leaves_no_gap_on_a_full_page() {
    let mut s = IndexState::default();
    fill(&mut s, &member(20), MAX_NOTES_PER_MEMBER + 5, 300);
    for i in 1..11 {
        fill(
            &mut s,
            &member(20 + i),
            MAX_NOTES_PER_MEMBER,
            200 - i as i64,
        );
    }
    let after = front().merge(&IndexState::default(), &s);
    assert_eq!(after.notes.len(), MAX_NOTES);
    assert!(front().merge(&after, &s) == after);
}

/// Clients must send both notes together.
#[test]
fn a_reply_to_a_forgotten_thread_needs_the_note_of_the_thread_with_it() {
    let p = front();
    let mut s = IndexState::default();
    for i in 0..10 {
        fill(&mut s, &member(20 + i), MAX_NOTES_PER_MEMBER, 100);
    }
    let old = start(&alice(), "old", 1);
    let reply = answer(&bob(), &old, "reply", 200);
    assert!(p.send_all(&s, [note(&old), note(&reply)]) == s);
    assert!(p.send_all(&s, [note(&reply), note(&old)]) == s);
    let both = slip_in(&slip_in(&IndexState::default(), note(&old)), note(&reply));
    let after = p.merge(&s, &both);
    assert!([old, reply]
        .iter()
        .all(|n| after.notes.contains_key(&n.post_id())));
}

// ─── The archive ─────────────────────────────────────────────────────

#[test]
fn the_archive_holds_the_threads_started_in_its_period() {
    let p = page(Page::Archive(100, 200));
    let empty = IndexState::default();
    let first = start(&alice(), "first", 100);
    let s = p.send_all(&empty, [&first, &start(&bob(), "last", 199)].map(note));
    assert_eq!(s.notes.len(), 2);
    for (what, date) in [("before", 99), ("after", 200), ("far", i64::MAX)] {
        p.refuses(&s, what, note(&start(&bob(), what, date)));
    }
    let tags = Tags(tag_list(&admin(), 1, &["books"]));
    p.refuses(&s, "tags", tags);
    p.refuses(
        &s,
        "stranger",
        note(&start(&cheats()[0].1, "never paid", 150)),
    );

    // A thread stays by itself, unless the admin hides it or bans its author.
    assert_eq!(p.send(&s, hidden(&first)).notes.len(), 1);
    assert_eq!(p.send(&s, banned(&bob(), 1)).notes.len(), 1);
    let more = p.send(&empty, note(&start(&carol(), "other copy", 150)));
    assert_eq!(p.exchange(&s, &more).notes.len(), 3);
}

#[test]
fn the_archive_keeps_a_thread_of_a_banned_member_if_others_replied() {
    let p = page(Page::Archive(100, 200));
    let first = start(&alice(), "first", 100);
    let replies = |by: &[Member]| -> Vec<Note> {
        let reply = |(i, by)| answer(by, &first, "reply", 9_000 + i as i64);
        by.iter().enumerate().map(reply).collect()
    };
    let with = |by: &[Member]| {
        let s = p.send(&IndexState::default(), note(&first));
        p.send_all(&s, replies(by).iter().map(note))
    };
    let gone = |s: &IndexState| p.send(s, banned(&alice(), 1)).notes.is_empty();
    assert!(gone(&with(&[])));
    assert!(gone(&with(&[alice()])), "their own reply does not count");
    let s = with(&[bob()]);
    assert!(!gone(&s));
    assert!(gone(&p.send(&s, banned(&bob(), 1))));
    assert!(gone(&p.send(&s, hidden(&replies(&[bob()])[0]))));

    // A few replies are enough, each by somebody else, the oldest first.
    let many = [
        bob(),
        bob(),
        alice(),
        carol(),
        member(20),
        member(21),
        member(22),
    ];
    let s = with(&many);
    let expected = replies(&many);
    let kept: Vec<&Note> = s.notes.values().filter(|n| !n.is_op()).collect();
    assert_eq!(kept.len(), REPLIES_IN_ARCHIVE);
    for i in [0, 3, 4] {
        assert!(kept.contains(&&expected[i]), "{i}");
    }
    // Too late for this thread: the box had let it go. It comes back with its first post.
    let empty = p.send(&with(&[]), banned(&alice(), 1));
    let reply = &expected[0];
    assert!(p.send(&empty, note(reply)).notes.is_empty());
    let both = [&first, reply].map(|n| (n.post_id(), n.clone()));
    let both = IndexState {
        notes: both.into(),
        ..Default::default()
    };
    assert_eq!(p.merge(&empty, &both).notes.len(), 2);
}

#[test]
fn replies_push_no_thread_out_of_the_archive() {
    let p = page(Page::Archive(0, 200));
    let mut s = IndexState::default();
    for i in 0..10 {
        fill(&mut s, &member(20 + i), THREADS_IN_ARCHIVE_PER_MEMBER, 100);
    }
    assert_eq!(s.notes.len(), THREADS_IN_ARCHIVE);
    let some: Vec<Note> = s.notes.values().take(20).cloned().collect();
    let more = p.send_all(
        &s,
        some.iter().map(|n| note(&answer(&bob(), n, "new", 150))),
    );
    assert_eq!(more.notes.len(), THREADS_IN_ARCHIVE + 20);
    // A newer thread takes the place of one.
    let s = p.send(&more, note(&start(&carol(), "new", 101)));
    let threads = s.notes.values().filter(|n| n.is_op()).count();
    assert_eq!(threads, THREADS_IN_ARCHIVE);
    // One member has only their own part.
    let s = p.send(&s, note(&start(&member(20), "one more", 101)));
    let theirs = s
        .notes
        .values()
        .filter(|n| n.head.author == member(20).id());
    assert!(theirs.count() <= THREADS_IN_ARCHIVE_PER_MEMBER);
}

// ─── Copies ──────────────────────────────────────────────────────────

#[test]
fn copies_notice_every_missing_note() {
    let p = front();
    let (s, [thread, ..]) = board(&p);
    // Older than the last activity of its thread.
    let more = p.send(&s, note(&answer(&carol(), &thread, "late", 1)));
    assert!(p.exchange(&s, &more) == more);
}

#[test]
fn a_new_note_does_not_send_the_whole_page() {
    let mut s = IndexState::default();
    for i in 0..10 {
        fill(&mut s, &member(20 + i), MAX_NOTES_PER_MEMBER, 1);
    }
    let more = slip_in(&s, note(&start(&carol(), "new", 2)));
    let known = summary::<IndexState>(&pack(&s)).unwrap();
    assert!(known.len() <= 4096);
    let missing = difference::<IndexState>(&pack(&more), &known).unwrap();
    assert!(missing.len() < pack(&more).len() / 50, "{}", missing.len());
    let p = front();
    assert!(p.receive(&s, &[&missing]).unwrap() == p.merge(&s, &more));
}

#[test]
fn copies_agree_when_a_member_has_two_credentials() {
    let p = front();
    let again = admitted_again(&alice());
    let with = |by: &Member| p.send(&IndexState::default(), note(&start(by, "first", 1)));
    let (a, b) = (with(&alice()), with(&again));
    assert!(a != b);
    p.exchange(&a, &b);
}

fn copies_agree_however_they_meet(p: Box, seed: u64) {
    let (base, [thread, reply, other]) = board(&p);
    let members = [alice(), bob(), carol()];
    let mut events = vec![];
    for (i, by) in members.iter().enumerate() {
        for j in 0..3 {
            let date = 200 + (i * j) as i64;
            let new = start(by, &format!("thread {j}"), date);
            events.push(note(&new));
            for (k, by) in members.iter().enumerate() {
                let text = format!("reply {k}");
                events.push(note(&answer(by, &new, &text, date + k as i64)));
            }
            events.push(note(&answer(by, &thread, &format!("reply {j}"), date)));
        }
    }
    for ts in [1, 2] {
        events.push(banned(&members[ts as usize], ts));
        if p.0.page == Page::Front {
            let tags = [["books", "a"], ["craft", "b"]][ts as usize - 1];
            events.push(Tags(tag_list(&admin(), ts, &tags)));
        }
    }
    events.extend([hidden(&reply), hidden(&other)]);
    p.agrees_however_copies_meet(&base, &events, seed);
}

#[test]
fn copies_of_the_front_page_agree_1() {
    copies_agree_however_they_meet(front(), 1);
}
#[test]
fn copies_of_the_front_page_agree_2() {
    copies_agree_however_they_meet(front(), 2);
}
#[test]
fn copies_of_a_tag_page_agree() {
    copies_agree_however_they_meet(craft(), 3);
}
#[test]
fn copies_of_the_archive_agree() {
    copies_agree_however_they_meet(page(Page::Archive(0, 1_000)), 4);
}
