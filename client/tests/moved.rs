//! Tests of a move: what goes from an older box into the new one.

use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{ban, hide, tag_list, testing::*};

const NONE: Moderation = Moderation {
    bans: std::collections::BTreeMap::new(),
    hidden: std::collections::BTreeMap::new(),
};

/// A thread by the first member, with these replies.
fn thread(replies: &[&PostV2]) -> ThreadShardState {
    ThreadShardState {
        op: Some(first()),
        replies: replies
            .iter()
            .map(|p| (p.post_id(), (*p).clone()))
            .collect(),
        ..Default::default()
    }
}

fn first() -> PostV2 {
    first_post(&member(1), "first", 1, &["books"])
}

fn answer(by: u8, text: &str) -> PostV2 {
    reply(&member(by), first().post_id(), text, 2)
}

/// What a new box holds after it was given what it lacks of this old one.
fn moved<P: Place>(place: &P, new: &P::Held, old: &P::Held, bans: &Moderation) -> P::Held {
    let rules = TestBox(place.settings(&board()));
    let (whole, missing) = carry(&rules.0, new, [old], bans);
    let missing = missing.expect("the new box lacks something");
    // Freenet makes a box only with contents that are valid by themselves.
    assert!(*new != P::Held::default() || rules.accepts(&missing));
    assert!(rules.merge(new, &missing) == whole);
    // The next one who comes by has nothing to do.
    assert!(carry(&rules.0, &whole, [old], bans) == (whole.clone(), None));
    whole
}

#[test]
fn a_whole_thread_moves_and_so_does_a_late_reply() {
    let place = ThreadBox(first().post_id());
    let [one, two, late] = ["one", "two", "late"].map(|text| answer(2, text));
    let mut old = thread(&[&one, &two]);
    let record = hide(&admin(), one.post_id(), 3, "a test");
    old.moderation = Moderation::from_hidden(record);
    let new = moved(&place, &Default::default(), &old, &NONE);
    assert_eq!(new, old);

    // Someone answers in the new box, and someone else in a tab from before the move.
    let after = answer(3, "after");
    let mut new = new;
    new.replies.insert(after.post_id(), after.clone());
    old.replies.insert(late.post_id(), late.clone());
    let whole = moved(&place, &new, &old, &NONE);
    let expected = [one, two, late, after];
    assert_eq!(whole.replies.len(), 4);
    assert!(expected
        .iter()
        .all(|p| whole.replies.contains_key(&p.post_id())));
}

#[test]
fn who_was_banned_after_the_move_does_not_come_back() {
    let place = ThreadBox(first().post_id());
    let (honest, spam) = (answer(2, "honest"), answer(3, "spam"));
    let old = thread(&[&honest, &spam]);
    let bans = Moderation::from_ban(ban(&admin(), member(3).id(), 5, "spam"));
    let whole = moved(&place, &Default::default(), &old, &bans);
    assert_eq!(
        whole.replies.into_keys().collect::<Vec<_>>(),
        [honest.post_id()]
    );
    assert!(whole.moderation.bans.contains_key(&member(3).id()));
}

#[test]
fn what_the_new_rules_refuse_does_not_keep_the_rest_out() {
    let place = ThreadBox(first().post_id());
    let replies: Vec<_> = (2..12).map(|by| answer(by, "good")).collect();
    let mut old = thread(&replies.iter().collect::<Vec<_>>());
    let good = old.clone();
    for (i, (_, cheat)) in cheats().into_iter().enumerate() {
        let bad = reply(&cheat, first().post_id(), "refused", 20 + i as i64);
        old.replies.insert(bad.post_id(), bad);
    }
    assert_eq!(moved(&place, &Default::default(), &old, &NONE), good);
    let new = thread(&[&replies[0]]);
    assert_eq!(moved(&place, &new, &old, &NONE), good);
}

#[test]
fn what_the_new_rules_refuse_does_not_take_the_place_of_the_rest() {
    let cheat = cheats().remove(0).1;
    let page = |first: u8, count: u8, from: i64, cheat: Option<&Member>| {
        let mut page = IndexState::default();
        for (by, i) in (first..first + count).flat_map(|by| (0..200).map(move |i| (by, i))) {
            let mut by = member(by);
            if let Some(cheat) = cheat {
                by = Member {
                    key: by.key,
                    ..cheat.clone()
                };
            }
            let note = first_post(&by, "text", from + i, &["books"]).note();
            page.notes.insert(note.post_id(), note);
        }
        page
    };
    let new = page(1, 7, 5000, None);
    let mut old = page(20, 5, 1000, None);
    old.add(page(40, 5, 9000, Some(&cheat)));
    let settings = List::Front.settings(&board());
    let (whole, _) = carry(&settings, &new, [&old], &NONE);
    assert_eq!(whole.notes.len(), 2000);
}

#[test]
fn the_front_page_moves_with_its_tags_and_the_newest_list_counts() {
    let notes = [first().note(), answer(2, "answer").note()];
    let old = IndexState {
        notes: notes.iter().map(|n| (n.post_id(), n.clone())).collect(),
        tags: Some(tag_list(&admin(), 1, &["books"])),
        ..Default::default()
    };
    let whole = moved(&List::Front, &Default::default(), &old, &NONE);
    assert_eq!(whole, old);
    let new = IndexState {
        tags: Some(tag_list(&admin(), 2, &["books", "craft"])),
        ..Default::default()
    };
    let whole = moved(&List::Front, &new, &old, &NONE);
    assert_eq!((whole.notes, whole.tags), (old.notes, new.tags));
}

#[test]
fn the_page_shows_what_has_arrived_from_any_of_the_boxes() {
    let named = |n: char| Contracts {
        thread: format!("1111111111111111111111111111111{n}"),
        ..board().contracts
    };
    let board = Board {
        contracts: named('4'),
        // Only the lists changed in one of the moves.
        earlier: vec![named('3'), named('3'), named('2')],
        ..board()
    };
    let place = ThreadBox(first().post_id());
    let mut page = Gathered::new(&board, place);
    let boxes: Vec<_> = page.addresses().collect();
    assert_eq!(boxes.len(), 3);
    assert_eq!(boxes[0], *board.thread(place.0).id());
    let texts = |page: &Gathered<ThreadBox>| {
        let (whole, missing) = page.whole(&board, &NONE)?;
        let texts = |held: ThreadShardState| {
            let mut texts: Vec<_> = held.replies.into_values().map(|p| p.body.content).collect();
            texts.sort();
            texts.join(" ")
        };
        Some((texts(whole), missing.map(texts)))
    };
    let some =
        |whole: &str, missing: Option<&str>| Some((whole.to_string(), missing.map(str::to_string)));
    let [a, b, c] = ["a", "b", "c"].map(|text| answer(2, text));

    assert_eq!(texts(&page), None);
    page.answer(&boxes[2], Some(thread(&[&a])));
    // Nobody knows yet what the new box lacks.
    assert_eq!(texts(&page), some("a", None));
    page.answer(&boxes[0], None);
    assert!(!page.is_complete());
    assert_eq!(texts(&page), some("a", Some("a")));
    page.answer(&boxes[1], Some(thread(&[&a, &b])));
    assert_eq!(texts(&page), some("a b", Some("a b")));
    assert!(page.is_complete());
    // Asked once more, it is sent once more, and not for each answer.
    page.ask_again();
    page.answer(&boxes[1], Some(thread(&[&a, &b])));
    page.answer(&boxes[2], Some(thread(&[&a])));
    assert!(!page.is_complete());
    assert_eq!(texts(&page), some("a b", None));
    page.answer(&boxes[0], None);
    assert_eq!(texts(&page), some("a b", Some("a b")));
    page.answer(&boxes[0], Some(thread(&[&a, &b, &c])));
    assert_eq!(texts(&page), some("a b c", None));

    // Before any move there is one box, and nothing to carry.
    let mut page = Gathered::new(&freechan_tools::testing::board(), place);
    let only = page.addresses().next().unwrap();
    page.answer(&only, Some(thread(&[&a])));
    assert_eq!((texts(&page), page.is_complete()), (some("a", None), true));
}

#[test]
fn a_missing_box_is_sent_once_for_each_time_it_is_asked_for() {
    let named = |n: char| Contracts {
        thread: format!("1111111111111111111111111111111{n}"),
        ..board().contracts
    };
    let board = Board {
        contracts: named('4'),
        earlier: vec![named('3'), named('2')],
        ..board()
    };
    let old = || Some(thread(&[&answer(2, "a")]));
    let new = || Gathered::new(&board, ThreadBox(first().post_id()));
    // How often a client sends when these boxes answer in this order.
    let sends = |page: &mut Gathered<ThreadBox>, answers: &[(usize, Option<ThreadShardState>)]| {
        let boxes: Vec<_> = page.addresses().collect();
        let sends = answers.iter().filter(|(from, held)| {
            page.answer(&boxes[*from], held.clone());
            let (whole, missing) = page.whole(&board, &NONE).unwrap_or_default();
            if missing.is_some() {
                page.sent(whole);
            }
            missing.is_some()
        });
        sends.count()
    };
    for answers in [
        vec![(2, old()), (0, None), (1, None)],
        vec![(0, None), (1, old()), (2, old())],
        // Asked for several times before the first answer.
        vec![(1, old()), (2, old()), (0, None), (0, None), (0, None)],
    ] {
        let mut page = new();
        assert_eq!(sends(&mut page, &answers), 1);
        page.ask_again();
        assert_eq!(sends(&mut page, &answers), 1);
        // Once it is there, only what it lacks.
        page.ask_again();
        assert_eq!(sends(&mut page, &[(0, Some(thread(&[])))]), 1);
        assert_eq!(sends(&mut page, &[(1, old()), (2, old())]), 0);
        let more = Some(thread(&[&answer(2, "b")]));
        assert_eq!(sends(&mut page, &[(1, more)]), 1);
    }
}

#[test]
fn a_ballot_through_a_banned_issuer_does_not_replace_a_good_one() {
    let stolen = key(77);
    let (good, bad) = (member(5), member_of(&stolen, 5));
    let place = ThreadBox(first().post_id());
    let old = |by: &Member, ts| {
        let id = first().post_id();
        let ballot = by.ballot(Some(&id), [(id, true)].into(), ts);
        let mut old = thread(&[]);
        old.add(ThreadShardState::from_change(DeltaPayload::Ballot(ballot)).unwrap());
        old
    };
    let bans = Moderation::from_ban(ban(&admin(), bad.issuer, 5, "stolen"));
    let settings = place.settings(&board());
    let older = [&old(&bad, 9), &old(&good, 3)];
    let (whole, _) = carry(&settings, &Default::default(), older, &bans);
    assert_eq!(whole.ballots.len(), 1);
}

#[test]
fn a_ban_that_missed_a_thread_reaches_it_on_a_board_that_never_moved() {
    let board = board();
    assert!(board.earlier.is_empty());
    let place = ThreadBox(first().post_id());
    let (good, bad) = (answer(3, "good"), answer(4, "bad"));
    let missed = thread(&[&good, &bad]);
    let bans = Moderation::from_ban(ban(&admin(), member(4).id(), 5, "a test"));
    let mut page = Gathered::new(&board, place);
    let address = page.addresses().next().unwrap();
    page.answer(&address, Some(missed.clone()));
    assert_eq!(page.whole(&board, &NONE), Some((missed.clone(), None)));

    let (whole, missing) = page.whole(&board, &bans).unwrap();
    assert_eq!(whole.replies.into_values().collect::<Vec<_>>(), [good]);
    let missing = missing.expect("the thread lacks the ban");
    let after = TestBox(place.settings(&board)).merge(&missed, &missing);
    page.answer(&address, Some(after.clone()));
    assert_eq!(page.whole(&board, &bans), Some((after, None)));
}
