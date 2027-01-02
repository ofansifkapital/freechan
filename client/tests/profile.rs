//! Tests of the page of a member, and of how its box is filled.

mod node;

use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_profile::{ProfileState, MAX_NOTES};
use freechan_tools::{ban, ban_issuer, hide, public, tag_list, testing::*};
use node::*;

fn alice() -> Member {
    member(10)
}

fn thread(by: &Member, text: &str, date: i64) -> Note {
    first_post(by, text, date, &["books"]).note()
}

fn answer(by: &Member, thread: &Note, text: &str, date: i64) -> Note {
    reply(by, thread.post_id(), text, date).note()
}

fn front(notes: &[&Note], changes: impl IntoIterator<Item = DeltaPayload>) -> IndexState {
    let mut front = IndexState::default();
    let notes = notes.iter().map(|n| DeltaPayload::Note((*n).clone()));
    let tags = DeltaPayload::Tags(tag_list(&admin(), 1, &["books"]));
    for change in notes.chain([tags]).chain(changes) {
        front.add(IndexState::from_change(change).unwrap());
    }
    front
}

fn held(notes: &[&Note]) -> ProfileState {
    let notes = notes.iter().map(|n| (n.post_id(), (*n).clone()));
    ProfileState {
        notes: notes.collect(),
        ..Default::default()
    }
}

/// Alice's box, which holds this, or does not exist.
fn her(board: &Board, held: Option<ProfileState>) -> Gathered<ProfileBox> {
    let mut boxes = Gathered::new(board, ProfileBox(alice().id()));
    let address = boxes.addresses().next().unwrap();
    boxes.answer(&address, held);
    boxes
}

fn ids(held: &ProfileState) -> Vec<Id> {
    held.notes.keys().copied().collect()
}

fn sorted<const N: usize>(notes: [&Note; N]) -> Vec<Id> {
    let mut ids = notes.map(Note::post_id);
    ids.sort();
    ids.into()
}

#[test]
fn the_box_gets_what_the_front_page_has_of_the_member_and_keeps_what_it_forgot() {
    let old = thread(&alice(), "long forgotten", 1);
    let other = thread(&member(11), "by another", 5);
    let [new, said] = [
        thread(&alice(), "new", 6),
        answer(&alice(), &other, "said", 7),
    ];
    let front = front(&[&other, &new, &said], []);
    let boxes = her(&board(), Some(held(&[&old])));
    let (whole, missing) = boxes.with_front(&board(), &front).unwrap();
    assert_eq!(ids(&whole), sorted([&old, &new, &said]));
    assert_eq!(ids(&missing.unwrap()), sorted([&new, &said]));
    // The next visitor has nothing to send.
    let boxes = her(&board(), Some(whole.clone()));
    assert_eq!(boxes.with_front(&board(), &front), Some((whole, None)));
}

#[test]
fn nothing_is_sent_before_every_older_box_has_answered() {
    let board = Board {
        contracts: contracts("3"),
        earlier: vec![contracts("2")],
        ..board()
    };
    let [old, new] = [thread(&alice(), "old", 1), thread(&alice(), "new", 6)];
    let front = front(&[&new], []);
    let mut boxes = her(&board, None);
    let (whole, missing) = boxes.with_front(&board, &front).unwrap();
    assert_eq!((ids(&whole), missing), (sorted([&new]), None));
    // A missing box is sent something only once.
    let older = boxes.addresses().nth(1).unwrap();
    boxes.answer(&older, Some(held(&[&old])));
    let (_, missing) = boxes.with_front(&board, &front).unwrap();
    assert_eq!(ids(&missing.unwrap()), sorted([&old, &new]));
}

#[test]
fn nothing_is_made_for_a_member_who_wrote_nothing() {
    let other = thread(&member(11), "by another", 5);
    let banned = DeltaPayload::Ban(ban(&admin(), alice().id(), 1, "spam"));
    let front = front(&[&other], [banned]);
    assert_eq!(her(&board(), None).with_front(&board(), &front), None);
    assert_eq!(profile(&ProfileState::default(), 100), None);
}

#[test]
fn bans_reach_the_box_and_so_do_hidden_posts_but_only_hers() {
    let stolen = key(77);
    let other = thread(&member(11), "by another", 5);
    let mine = thread(&alice(), "mine", 1);
    let [bad, fine] = ["bad", "fine"].map(|text| answer(&alice(), &other, text, 2));
    let theirs = answer(&member_of(&stolen, 10), &other, "by the thief", 3);
    let box_of = || her(&board(), Some(held(&[&mine, &bad, &fine, &theirs])));
    let hidden = |note: &Note| DeltaPayload::Tombstone(hide(&admin(), note.post_id(), 1, "spam"));
    let thief = DeltaPayload::Ban(ban_issuer(&admin(), public(&stolen), &[], 1, "stolen"));

    let page = front(&[&other], [hidden(&bad), hidden(&other), thief]);
    let (whole, missing) = box_of().with_front(&board(), &page).unwrap();
    assert_eq!(ids(&whole), sorted([&mine, &fine]));
    let sent = missing.unwrap().moderation;
    assert_eq!(sent.hidden.into_keys().collect::<Vec<_>>(), [bad.post_id()]);
    assert_eq!(sent.bans.into_keys().collect::<Vec<_>>(), [public(&stolen)]);
    let next = her(&board(), Some(whole.clone()));
    assert_eq!(next.with_front(&board(), &page), Some((whole, None)));

    // First posts stay, as in the rest of the board.
    let out = DeltaPayload::Ban(ban(&admin(), alice().id(), 1, "spam"));
    let (whole, missing) = box_of()
        .with_front(&board(), &front(&[&other], [out]))
        .unwrap();
    assert_eq!(ids(&whole), [mine.post_id()]);
    assert!(missing.is_some());
}

#[test]
fn a_full_box_is_not_sent_what_it_would_throw_away() {
    let other = thread(&member(11), "by another", 1);
    let many: Vec<Note> = (0..MAX_NOTES)
        .map(|i| answer(&alice(), &other, &format!("{i}"), 100))
        .collect();
    let full = held(&many.iter().collect::<Vec<_>>());
    let old = answer(&alice(), &other, "older than all", 2);
    let front = front(&[&other, &old], []);
    let (whole, missing) = her(&board(), Some(full.clone()))
        .with_front(&board(), &front)
        .unwrap();
    assert!(whole == full && missing.is_none());
}

#[test]
fn the_page_has_the_newest_first_and_the_name_that_was_chosen_last() {
    let named = |name: &str, thread: Option<Id>, text_: &str, date| {
        let title = thread.is_none().then(|| "title".into());
        let tags = title.iter().map(|_: &String| "books".into()).collect();
        let nickname = Some(name.into());
        let body = SigningBodyV2 {
            thread_id: thread,
            nickname,
            title,
            tags,
            ..text(text_, date)
        };
        alice().write(body).note()
    };
    let one = named("first_name", None, "one", 10);
    let two = named("second_name", None, "two", 20);
    let [a, b] = [1, 2].map(|n| Id::new([n; 32]));
    let replies = [(a, "a", 11), (b, "b", 12), (a, "c", 30), (a, "late", 9_999)]
        .map(|(thread, text, date)| named("last_name", Some(thread), text, date));
    let [x, y, z, late] = &replies;
    let page = profile(&held(&[&one, &two, x, y, z, late]), 100).unwrap();
    // The date of the last one is false, so it does not count as the newest.
    assert_eq!(page.author.nickname.as_deref(), Some("last_name"));
    assert_eq!(page.author.id, alice().id());
    let titles: Vec<_> = page.threads.iter().map(|t| &t.excerpt[..]).collect();
    assert_eq!(titles, ["two", "one"]);
    assert!(page.threads.iter().all(|t| t.posts.is_none()));
    let answers = Answers::by_thread(&page.replies);
    let shown = |one: &Answers| {
        let lines = one.lines.iter().map(|l| l.text.clone());
        (one.thread, lines.collect::<Vec<_>>())
    };
    let shown: Vec<_> = answers.iter().map(shown).collect();
    let words = |all: &[&str]| all.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let late_date = page.replies.last().unwrap();
    assert_eq!(late_date.1.text, "late", "a date in the future comes last");
    assert_eq!(shown, [(a, words(&["c", "a", "late"])), (b, words(&["b"]))]);
}

#[test]
fn links_to_a_member_can_be_read_again() {
    let member = alice().id();
    for (replies, page, end) in [
        (false, 1, ""),
        (false, 3, "/page/3"),
        (true, 1, "/replies"),
        (true, 2, "/replies/page/2"),
    ] {
        let route = Route::Member {
            member,
            replies,
            page,
        };
        let link = format!("#/u/{}{end}", hex(&member[..]));
        assert_eq!(route.to_string(), link);
        assert_eq!(Route::parse(&link), Some(route));
    }
    for wrong in ["#/u", "#/u/12", &format!("#/u/{}/more", hex(&member[..]))] {
        assert_eq!(Route::parse(wrong), None, "{wrong}");
    }
}

/// On a node: the first visitor makes the box, and after a move the next one carries it.
#[tokio::test]
async fn visitors_make_the_box_and_carry_it_after_a_move() {
    let (address, _) = node().await;
    let mut node = Node::connect(&address).await.unwrap();
    let first = thread(&alice(), "first", 1);
    let before = Board {
        contracts: contracts("2"),
        ..board()
    };
    let after = Board {
        contracts: contracts("3"),
        earlier: vec![contracts("2"), old_board().contracts],
        ..board()
    };
    let code3 = async |p| Ok(code_of(p, "3"));
    let place = ProfileBox(alice().id());

    let boxes = gather(&mut node, &before, [place]).await.unwrap().remove(0);
    let found = boxes.with_front(&before, &front(&[&first], []));
    let missing = found.unwrap().1.unwrap();
    deliver(&mut node, &before, &code2, &place, &missing)
        .await
        .unwrap();

    // The front page has forgotten it meanwhile.
    let boxes = gather(&mut node, &after, [place]).await.unwrap().remove(0);
    let (whole, missing) = boxes.with_front(&after, &front(&[], [])).unwrap();
    assert_eq!(ids(&whole), [first.post_id()]);
    deliver(&mut node, &after, &code3, &place, &missing.unwrap())
        .await
        .unwrap();
    let new = node.read(place.address(&after).id()).await.unwrap();
    assert_eq!(new, Some(whole));
}
