//! Keeping threads, their files, and the pages that everyone keeps.

mod node;

use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_profile::ProfileState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{ban, hide, tag_list, testing::*};
use freenet_stdlib::prelude::ContractInstanceId;
use node::*;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

const DATE: i64 = 1_798_000_000;

struct Place {
    server: String,
    boxes: Store,
    delegates: Arc<Mutex<Delegates>>,
    /// What the node serves at each path.
    served: Mutex<HashMap<String, Vec<u8>>>,
    /// The paths that were asked for.
    loaded: Mutex<Vec<String>>,
}

fn keeper() -> Keeper {
    Keeper::new(b"the built delegate".to_vec(), None)
}

fn avif(n: u8) -> Vec<u8> {
    [&b"\0\0\0\x10ftypavif\0\0\0\0"[..], &[n; 40]].concat()
}

/// A small WebP picture.
fn webp(n: u8) -> Vec<u8> {
    let mut file = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f\0\0\0\0".to_vec();
    file.extend([n; 20]);
    file
}

fn with(mut post: PostV2, by: u8, file: &File, preview: Option<&File>) -> PostV2 {
    post.body.attachment = Some(Attachment {
        file: file.clone(),
        preview: preview.cloned(),
    });
    member(by).write(post.body)
}

fn page(first: &PostV2, replies: &[&PostV2]) -> (ThreadShardState, ThreadPage) {
    let thread = ThreadShardState {
        op: Some(first.clone()),
        replies: replies
            .iter()
            .map(|p| (p.post_id(), (*p).clone()))
            .collect(),
        ..Default::default()
    };
    let shown = shown(&thread);
    (thread, shown)
}

fn shown(thread: &ThreadShardState) -> ThreadPage {
    let id = thread.op.as_ref().unwrap().post_id();
    thread_page(id, thread, &Weights::default()).unwrap()
}

fn files(page: &ThreadPage) -> Vec<Attachment> {
    page.attachments().cloned().collect()
}

impl Place {
    async fn new() -> Self {
        let (server, boxes, delegates) = node_with_delegates().await;
        let (served, loaded) = Default::default();
        Self {
            server,
            boxes,
            delegates,
            served,
            loaded,
        }
    }

    async fn connect(&self) -> Node {
        Node::connect(&self.server).await.unwrap()
    }

    /// Makes the box of a file. `there` is whether the node has it.
    fn file(&self, bytes: &[u8], name: &str, there: bool) -> File {
        let (new, contents, file) = pack_file(bytes, name).unwrap();
        self.serve(&file, bytes);
        if there {
            insert(&self.boxes, new, contents);
        }
        file
    }

    fn serve(&self, file: &File, bytes: &[u8]) {
        let path = path(&file.address, &file.name);
        self.served.lock().unwrap().insert(path, bytes.to_vec());
    }

    async fn load(&self, path: String, limit: usize) -> Result<Option<Vec<u8>>, String> {
        self.loaded.lock().unwrap().push(path.clone());
        let bytes = self.served.lock().unwrap().get(&path).cloned();
        let bytes = bytes.ok_or("no")?;
        Ok((bytes.len() <= limit).then_some(bytes))
    }

    async fn publish(&self, board: &Board, version: &'static str, thread: &ThreadShardState) {
        let code = async |p| Ok(code_of(p, version));
        let place = ThreadBox(thread.op.as_ref().unwrap().post_id());
        deliver(&mut self.connect().await, board, &code, &place, thread)
            .await
            .unwrap();
    }

    /// After a click on "Keep".
    async fn keep(&self, board: &Board, page: &ThreadPage) -> Result<Option<Progress>, String> {
        self.update(board, page, true).await
    }

    /// When somebody opens the thread.
    async fn visit(&self, board: &Board, page: &ThreadPage) -> Result<Option<Progress>, String> {
        self.update(board, page, false).await
    }

    async fn update(
        &self,
        board: &Board,
        page: &ThreadPage,
        begin: bool,
    ) -> Result<Option<Progress>, String> {
        let (mut node, thread) = (self.connect().await, ThreadBox(page.posts[0].at.thread_id));
        let load = async |path, limit| self.load(path, limit).await;
        keeper()
            .keep_chosen(
                &mut node,
                board,
                &thread,
                &files(page),
                begin,
                &load,
                |_| true,
            )
            .await
    }

    async fn is_kept(&self, board: &Board, thread: Id) -> Result<bool, String> {
        keeper()
            .is_kept(&mut self.connect().await, board, &ThreadBox(thread))
            .await
    }

    /// As the page does it: once more if another tab is busy.
    async fn let_go(&self, board: &Board, thread: Id) {
        for _ in 0..20 {
            let mut node = self.connect().await;
            let ended = keeper()
                .let_go_of_chosen(&mut node, board, &ThreadBox(thread))
                .await;
            if ended.is_ok() {
                return;
            }
        }
        panic!("it cannot let go");
    }

    /// The boxes that the node keeps.
    fn kept(&self) -> BTreeSet<Id> {
        let all = self.delegates.lock().unwrap();
        let boxes = all.registered.values().flatten();
        boxes.map(|address| Id::new(**address)).collect()
    }

    fn is_noteless(&self) -> bool {
        self.delegates.lock().unwrap().notes.is_empty()
    }

    /// Whether nothing is subscribed to, nor noted.
    fn is_free(&self) -> bool {
        let all = self.delegates.lock().unwrap();
        all.registered.values().all(Option::is_none) && all.notes.is_empty()
    }

    fn is_clean(&self) -> bool {
        let all = self.delegates.lock().unwrap();
        all.registered.is_empty() && all.notes.is_empty()
    }
}

fn thread_box(board: &Board, first: &PostV2) -> Id {
    Id::new(**board.thread(first.post_id()).id())
}

fn done(kept: usize, missing: usize, of: usize) -> Result<Option<Progress>, String> {
    Ok(Some(Progress { kept, missing, of }))
}

#[tokio::test]
async fn it_keeps_a_thread_with_its_files_and_lets_go_of_all() {
    let (at, board) = (Place::new().await, new_board());
    let picture = at.file(&avif(1), "image.avif", true);
    let small = at.file(&webp(1), "preview.webp", true);
    let first = first_post(&member(1), "first", DATE, &["books"]);
    let first = with(first, 1, &picture, Some(&small));
    let (thread, shown) = page(&first, &[]);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.is_kept(&board, first.post_id()).await, Ok(false));
    assert_eq!(at.keep(&board, &shown).await, done(2, 0, 2));
    assert_eq!(
        at.kept(),
        [thread_box(&board, &first), picture.address, small.address].into()
    );
    assert_eq!(at.is_kept(&board, first.post_id()).await, Ok(true));

    // Nothing is loaded twice.
    at.loaded.lock().unwrap().clear();
    assert_eq!(at.keep(&board, &shown).await, done(2, 0, 2));
    assert!(at.loaded.lock().unwrap().is_empty());

    at.let_go(&board, first.post_id()).await;
    assert!(at.is_clean());
    assert_eq!(at.is_kept(&board, first.post_id()).await, Ok(false));
}

#[tokio::test]
async fn opening_it_again_adds_new_files_and_lets_go_of_hidden_and_banned_ones() {
    let (at, board) = (Place::new().await, new_board());
    let mut files = vec![];
    for n in 0..4 {
        files.push(at.file(&avif(n), "image.avif", true));
    }
    let first = first_post(&member(1), "first", DATE, &["books"]);
    let id = first.post_id();
    let answer = |by, n: usize| {
        let post = reply(&member(by), id, "picture", DATE + n as i64);
        with(post, by, &files[n], None)
    };
    let (hidden, banned, later) = (answer(2, 0), answer(3, 1), answer(4, 2));
    let (thread, before) = page(&first, &[&hidden, &banned]);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &before).await, done(2, 0, 2));

    // A ban takes the post away, and hiding leaves it there.
    let (mut thread, _) = page(&first, &[&hidden, &later]);
    let record = hide(&admin(), hidden.post_id(), DATE, "a test");
    thread.moderation.hidden.insert(hidden.post_id(), record);
    assert_eq!(at.keep(&board, &shown(&thread)).await, done(1, 0, 1));
    assert_eq!(
        at.kept(),
        [thread_box(&board, &first), files[2].address].into()
    );
    at.let_go(&board, id).await;
    assert!(at.is_clean());
}

#[tokio::test]
async fn it_keeps_nothing_that_the_page_would_not_show_and_never_loads_it_again() {
    let (at, board) = (Place::new().await, new_board());
    let good = at.file(&avif(9), "image.avif", true);
    let mut false_ones = vec![];
    // A box with another program, which serves a good picture.
    let other = contract(b"something else", vec![7]);
    let mut foreign = good.clone();
    foreign.address = Id::new(**other.key().id());
    insert(&at.boxes, other, vec![1; 100]);
    at.serve(&foreign, &avif(9));
    false_ones.push((foreign, false));
    // A good picture, but its box holds far more.
    let large = [&avif(8)[..], &vec![0; MAX_BOX]].concat();
    let mut large = at.file(&large, "image.avif", true);
    large.hash = Id::new(blake3::hash(&avif(8)).into());
    at.serve(&large, &avif(8));
    false_ones.push((large, false));
    // Something else, and then a picture that is not the one of the post.
    false_ones.push((at.file(b"PK, a ZIP file", "image.avif", true), false));
    let mut wrong = at.file(&avif(7), "image.avif", true);
    wrong.hash = Id::new([7; 32]);
    false_ones.push((wrong, false));
    // Only a preview may be a WebP picture, and only that.
    false_ones.push((at.file(&webp(6), "image.avif", true), false));
    false_ones.push((at.file(&avif(6), "preview.webp", true), true));
    let large = [webp(5), vec![0; 200_000]].concat();
    false_ones.push((at.file(&large, "preview.webp", true), true));

    let first = first_post(&member(1), "first", DATE, &["books"]);
    let first = with(first, 1, &good, None);
    let fine = at.file(&avif(5), "image.avif", true);
    let mut posts = vec![];
    let mut expected = BTreeSet::from([thread_box(&board, &first), good.address]);
    for (n, (file, preview)) in false_ones.iter().enumerate() {
        let post = reply(&member(2), first.post_id(), "false", DATE + 1 + n as i64);
        posts.push(match preview {
            false => with(post, 2, file, None),
            true => {
                expected.insert(fine.address);
                with(post, 2, &fine, Some(file))
            }
        });
    }
    let (thread, shown) = page(&first, &posts.iter().collect::<Vec<_>>());
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &shown).await, done(2, 0, 2));
    assert_eq!(at.kept(), expected);

    at.loaded.lock().unwrap().clear();
    let before = at.delegates.lock().unwrap().requests;
    assert_eq!(at.keep(&board, &shown).await, done(2, 0, 2));
    assert!(at.loaded.lock().unwrap().is_empty());
    // It reads the notes of two boxes, checks two files, and writes its own. It asks for no file.
    assert_eq!(at.delegates.lock().unwrap().requests - before, 6);
    at.let_go(&board, first.post_id()).await;
    assert!(at.is_clean());
}

#[tokio::test]
async fn a_false_claim_does_not_keep_out_the_true_one() {
    let (at, board) = (Place::new().await, new_board());
    let good = at.file(&avif(1), "image.avif", true);
    let mut lie = good.clone();
    lie.hash = Id::new([1; 32]);
    let first = with(
        first_post(&member(1), "first", DATE, &["books"]),
        1,
        &lie,
        None,
    );
    let honest = with(
        reply(&member(2), first.post_id(), "a", DATE + 1),
        2,
        &good,
        None,
    );
    let (thread, whole) = page(&first, &[&honest]);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &page(&first, &[]).1).await, done(0, 0, 0));
    assert_eq!(at.keep(&board, &whole).await, done(1, 0, 1));
    assert!(at.kept().contains(&good.address));
}

#[tokio::test]
async fn a_file_that_is_missing_comes_the_next_time() {
    let (at, board) = (Place::new().await, new_board());
    let here = at.file(&avif(1), "image.avif", true);
    let late = at.file(&avif(2), "image.avif", false);
    let first = with(
        first_post(&member(1), "first", DATE, &["books"]),
        1,
        &here,
        None,
    );
    let answer = with(
        reply(&member(2), first.post_id(), "a", DATE + 1),
        2,
        &late,
        None,
    );
    let (thread, shown) = page(&first, &[&answer]);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &shown).await, done(1, 1, 2));
    at.file(&avif(2), "image.avif", true);
    // The node is too busy to give the file.
    let path = path(&late.address, &late.name);
    let bytes = at.served.lock().unwrap().remove(&path).unwrap();
    assert_eq!(at.keep(&board, &shown).await, done(1, 1, 2));
    at.serve(&late, &bytes);
    assert_eq!(at.keep(&board, &shown).await, done(2, 0, 2));
}

#[tokio::test]
async fn two_threads_can_keep_the_same_file() {
    let (at, board) = (Place::new().await, new_board());
    let file = at.file(&avif(1), "image.avif", true);
    let mut firsts = vec![];
    for title in ["one", "two"] {
        let first = with(
            first_post(&member(1), title, DATE, &["books"]),
            1,
            &file,
            None,
        );
        let (thread, shown) = page(&first, &[]);
        at.publish(&board, "2", &thread).await;
        assert_eq!(at.keep(&board, &shown).await, done(1, 0, 1));
        firsts.push(first);
    }
    at.let_go(&board, firsts[0].post_id()).await;
    assert_eq!(
        at.kept(),
        [thread_box(&board, &firsts[1]), file.address].into()
    );
}

#[tokio::test]
async fn after_a_move_it_lets_go_of_the_old_box_only_when_the_new_one_has_all_posts() {
    let (at, old, new) = (Place::new().await, old_board(), new_board());
    let file = at.file(&avif(1), "image.avif", true);
    let first = with(
        first_post(&member(1), "first", DATE, &["books"]),
        1,
        &file,
        None,
    );
    let answer = reply(&member(2), first.post_id(), "a", DATE + 1);
    let (whole, shown) = page(&first, &[&answer]);
    at.publish(&old, "1", &whole).await;
    assert_eq!(at.keep(&old, &shown).await, done(1, 0, 1));
    assert_eq!(at.is_kept(&new, first.post_id()).await, Ok(true));

    // Nobody has carried it.
    assert!(at.keep(&new, &shown).await.is_err());
    assert_eq!(at.kept(), [thread_box(&old, &first), file.address].into());
    // Only a part was carried.
    at.publish(&new, "2", &page(&first, &[]).0).await;
    assert_eq!(at.keep(&new, &shown).await, done(1, 0, 1));
    let both = [
        thread_box(&old, &first),
        thread_box(&new, &first),
        file.address,
    ];
    assert_eq!(at.kept(), both.into());
    at.publish(&new, "2", &whole).await;
    assert_eq!(at.keep(&new, &shown).await, done(1, 0, 1));
    assert_eq!(at.kept(), both[1..].iter().copied().collect());
    at.let_go(&new, first.post_id()).await;
    assert!(at.is_clean());
}

/// The first post, and six replies with a file each.
fn with_six_files(at: &Place) -> (Id, ThreadShardState, ThreadPage) {
    let first = first_post(&member(1), "first", DATE, &["books"]);
    let mut posts = vec![];
    for i in 0..6 {
        let file = at.file(&avif(i), "image.avif", true);
        let post = reply(&member(2), first.post_id(), "a", DATE + i as i64);
        posts.push(with(post, 2, &file, None));
    }
    let (thread, shown) = page(&first, &posts.iter().collect::<Vec<_>>());
    (first.post_id(), thread, shown)
}

/// What two tabs do at the same time, the second after so many requests of the first. At the end the node keeps
/// all or nothing, and nothing that nobody knows of.
#[tokio::test]
async fn two_tabs_do_not_get_in_each_others_way() {
    for by_page in [false, true] {
        for lets_go in [false, true] {
            for is_kept in [false, true] {
                for after in 1..40 {
                    let (at, board) = (Place::new().await, new_board());
                    at.delegates.lock().unwrap().by_page = by_page;
                    at.delegates.lock().unwrap().can_leave = by_page;
                    let (id, thread, shown) = with_six_files(&at);
                    at.publish(&board, "2", &thread).await;
                    if is_kept {
                        assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
                    }
                    at.delegates.lock().unwrap().requests = 0;
                    let first_ended = Mutex::new(false);
                    let first = async {
                        let ended = at.update(&board, &shown, !is_kept).await;
                        *first_ended.lock().unwrap() = true;
                        ended
                    };
                    let second = async {
                        while at.delegates.lock().unwrap().requests < after
                            && !*first_ended.lock().unwrap()
                        {
                            tokio::task::yield_now().await;
                        }
                        match lets_go {
                            true => at.let_go(&board, id).await,
                            false => drop(at.keep(&board, &shown).await),
                        }
                    };
                    tokio::join!(first, second).0.ok();
                    let what = format!("{by_page} {lets_go} {is_kept} {after}");
                    let now = at.is_kept(&board, id).await.unwrap();
                    assert!(now || lets_go, "{what}");
                    assert!(!(now && lets_go && is_kept), "{what}: brought back");
                    if now {
                        assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6), "{what}");
                        assert_eq!(at.kept().len(), 7, "{what}");
                        at.let_go(&board, id).await;
                    }
                    // Outside the browser, a note can stay behind. The next visit finds it.
                    assert!(at.kept().is_empty(), "{what}");
                    assert!(at.is_free() || !by_page, "{what}");
                }
            }
        }
    }
}

#[tokio::test]
async fn a_full_disk_loses_nothing_that_is_kept() {
    let (at, board) = (Place::new().await, new_board());
    let (id, thread, shown) = with_six_files(&at);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
    let mut fewer = shown.clone();
    fewer.posts.pop();
    at.delegates.lock().unwrap().full = true;
    assert!(at.keep(&board, &fewer).await.is_err());
    assert_eq!(at.is_kept(&board, id).await, Ok(true));
    at.delegates.lock().unwrap().full = false;
    at.let_go(&board, id).await;
    assert!(at.is_clean());
}

#[tokio::test]
async fn a_visit_repairs_what_the_node_has_lost() {
    let (at, board) = (Place::new().await, new_board());
    let (_, thread, shown) = with_six_files(&at);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
    for held in at.delegates.lock().unwrap().registered.values_mut() {
        *held = None;
    }
    assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
    assert_eq!(at.kept().len(), 7);
}

/// This takes 10 seconds. If it waited for them, it would take minutes.
#[tokio::test]
async fn files_that_do_not_exist_do_not_hold_up_the_others() {
    let (at, board) = (Place::new().await, new_board());
    let good = at.file(&avif(1), "image.avif", true);
    let first = first_post(&member(1), "first", DATE, &["books"]);
    let mut posts = vec![with(
        reply(&member(1), first.post_id(), "a", DATE),
        1,
        &good,
        None,
    )];
    for n in 0..8 {
        let mut lost = good.clone();
        lost.address = Id::new([&[0, n][..], &[0; 30]].concat().try_into().unwrap());
        let sought = ContractInstanceId::new(lost.address.into_array());
        at.delegates.lock().unwrap().sought.insert(sought);
        let post = reply(&member(2), first.post_id(), "a", DATE + 1 + n as i64);
        posts.push(with(post, 2, &lost, None));
    }
    let (thread, shown) = page(&first, &posts.iter().collect::<Vec<_>>());
    at.publish(&board, "2", &thread).await;
    let load = async |path, limit| at.load(path, limit).await;
    let mut node = at.connect().await;
    let keeper = keeper();
    let say = |progress: Progress| progress.kept == 0;
    let (place, files) = (ThreadBox(first.post_id()), files(&shown));
    let ended = keeper.keep_chosen(&mut node, &board, &place, &files, true, &load, say);
    let ended = tokio::time::timeout(std::time::Duration::from_secs(20), ended).await;
    assert_eq!(ended, Ok(Ok(None)));
    assert!(at.kept().contains(&good.address));
}

#[tokio::test]
async fn an_empty_new_tag_page_does_not_replace_the_old_one() {
    let (at, old, new) = (Place::new().await, old_board(), new_board());
    let list = List::Tag("books".into());
    let address = |board: &Board| Id::new(**board.list(&list).id());
    let mut node = at.connect().await;
    let code = |version| async move |p| Ok(code_of(p, version));
    let front = IndexState {
        tags: Some(tag_list(&admin(), 1, &["books"])),
        ..Default::default()
    };
    deliver(&mut node, &new, &code("2"), &List::Front, &front)
        .await
        .unwrap();
    let first = first_post(&member(1), "first", DATE, &["books"]);
    let mut full = IndexState::default();
    full.add(IndexState::from_change(DeltaPayload::Note(first.note())).unwrap());
    deliver(&mut node, &old, &code("1"), &list, &full)
        .await
        .unwrap();
    keeper().keep_page(&mut node, &old, &list).await.unwrap();
    deliver(&mut node, &new, &code("2"), &list, &IndexState::default())
        .await
        .unwrap();
    keeper().keep_page(&mut node, &new, &list).await.unwrap();
    assert_eq!(at.kept(), [address(&old), address(&new)].into());
    deliver(&mut node, &new, &code("2"), &list, &full)
        .await
        .unwrap();
    keeper().keep_page(&mut node, &new, &list).await.unwrap();
    assert_eq!(at.kept(), [address(&new)].into());
}

/// Wherever it stops, opening the thread again finishes it, and letting go leaves nothing behind.
#[tokio::test]
async fn it_can_stop_anywhere() {
    let board = new_board();
    for finish in [false, true] {
        for n in 0.. {
            let at = Place::new().await;
            let mut posts = vec![];
            let first = first_post(&member(1), "first", DATE, &["books"]);
            for i in 0..6 {
                let file = at.file(&avif(i), "image.avif", true);
                let post = reply(&member(2), first.post_id(), "a", DATE + i as i64);
                posts.push(with(post, 2, &file, None));
            }
            let (thread, all) = page(&first, &posts.iter().collect::<Vec<_>>());
            let few = page(&first, &[&posts[0], &posts[5]]).1;
            at.publish(&board, "2", &thread).await;
            let stop = |n| {
                let mut known = at.delegates.lock().unwrap();
                (known.requests, known.breaks_at) = (0, n);
            };
            stop(Some(n));
            // Adding, and then taking away.
            let ended = match at.keep(&board, &all).await {
                Ok(_) => at.keep(&board, &few).await.is_ok(),
                Err(_) => false,
            };
            stop(None);
            if finish {
                assert_eq!(at.keep(&board, &all).await, done(6, 0, 6), "stopped at {n}");
                assert_eq!(at.kept().len(), 7, "stopped at {n}");
            }
            at.let_go(&board, first.post_id()).await;
            assert!(at.is_clean(), "stopped at {n}");
            if ended {
                assert!(n > 20);
                break;
            }
        }
    }
}

#[tokio::test]
async fn it_stops_when_another_tab_lets_go() {
    let (at, board) = (Place::new().await, new_board());
    let (id, thread, shown) = with_six_files(&at);
    at.publish(&board, "2", &thread).await;
    let count = Mutex::new(0);
    let load = async |path, limit| {
        *count.lock().unwrap() += 1;
        if *count.lock().unwrap() == 6 {
            at.let_go(&board, id).await;
        }
        at.load(path, limit).await
    };
    let mut node = at.connect().await;
    let ended = keeper()
        .keep_chosen(
            &mut node,
            &board,
            &ThreadBox(id),
            &files(&shown),
            true,
            &load,
            |_| true,
        )
        .await;
    assert_eq!(ended, Ok(None));
    assert!(at.is_clean());
}

#[tokio::test]
async fn a_web_page_lets_go_as_far_as_freenet_can() {
    for can_leave in [false, true] {
        let (at, board) = (Place::new().await, new_board());
        at.delegates.lock().unwrap().by_page = true;
        at.delegates.lock().unwrap().can_leave = can_leave;
        let file = at.file(&avif(1), "image.avif", true);
        let first = first_post(&member(1), "first", DATE, &["books"]);
        let first = with(first, 1, &file, None);
        let (thread, shown) = page(&first, &[]);
        at.publish(&board, "2", &thread).await;
        for _ in 0..2 {
            assert_eq!(at.keep(&board, &shown).await, done(1, 0, 1));
            at.let_go(&board, first.post_id()).await;
            assert_eq!(at.is_kept(&board, first.post_id()).await, Ok(false));
            assert!(at.delegates.lock().unwrap().notes.is_empty());
            assert_eq!(at.is_free(), can_leave);
        }
    }
}

/// An update must not bring back what another tab let go of a moment ago.
#[tokio::test]
async fn it_brings_nothing_back_when_another_tab_lets_go_just_before() {
    for after in 1..=4 {
        let (at, board) = (Place::new().await, new_board());
        let file = at.file(&avif(1), "image.avif", true);
        let first = first_post(&member(1), "first", DATE, &["books"]);
        let first = with(first, 1, &file, None);
        let (thread, shown) = page(&first, &[]);
        at.publish(&board, "2", &thread).await;
        assert_eq!(at.keep(&board, &shown).await, done(1, 0, 1));
        // The other tab gets its turn after this many requests.
        at.delegates.lock().unwrap().requests = 0;
        let other = async {
            while at.delegates.lock().unwrap().requests < after {
                tokio::task::yield_now().await;
            }
            at.let_go(&board, first.post_id()).await;
        };
        let (ended, ()) = tokio::join!(at.keep(&board, &shown), other);
        assert!(ended.is_ok());
        assert!(at.is_clean(), "after {after} requests");
    }
}

#[tokio::test]
async fn it_stops_when_it_is_told_to() {
    let (at, board) = (Place::new().await, new_board());
    let first = first_post(&member(1), "first", DATE, &["books"]);
    let mut posts = vec![];
    for i in 0..10 {
        let file = at.file(&avif(i), "image.avif", true);
        let post = reply(&member(2), first.post_id(), "a", DATE + i as i64);
        posts.push(with(post, 2, &file, None));
    }
    let (thread, shown) = page(&first, &posts.iter().collect::<Vec<_>>());
    at.publish(&board, "2", &thread).await;
    let (mut node, id) = (at.connect().await, first.post_id());
    let load = async |path, limit| at.load(path, limit).await;
    let say = |progress: Progress| progress.kept < 4;
    let ended = keeper()
        .keep_chosen(
            &mut node,
            &board,
            &ThreadBox(id),
            &files(&shown),
            true,
            &load,
            say,
        )
        .await;
    assert_eq!(ended, Ok(None));
    assert_eq!(at.kept().len(), 9);
    at.let_go(&board, id).await;
    assert!(at.is_clean());
}

#[tokio::test]
async fn everyone_keeps_a_list_and_its_older_box_until_the_new_one_has_begun() {
    let (at, old, new) = (Place::new().await, old_board(), new_board());
    let front = IndexState {
        tags: Some(tag_list(&admin(), 1, &["books"])),
        ..Default::default()
    };
    let address = |board: &Board| Id::new(**board.list(&List::Front).id());
    let mut node = at.connect().await;
    let code = |version| async move |p| Ok(code_of(p, version));
    deliver(&mut node, &old, &code("1"), &List::Front, &front)
        .await
        .unwrap();
    keeper()
        .keep_page(&mut node, &old, &List::Front)
        .await
        .unwrap();
    assert!(keeper()
        .keep_page(&mut node, &new, &List::Front)
        .await
        .is_err());
    assert_eq!(at.kept(), [address(&old)].into());
    // Anyone can make an empty box in its place.
    let empty = IndexState::default();
    deliver(&mut node, &new, &code("2"), &List::Front, &empty)
        .await
        .unwrap();
    keeper()
        .keep_page(&mut node, &new, &List::Front)
        .await
        .unwrap();
    assert_eq!(at.kept(), [address(&old), address(&new)].into());
    deliver(&mut node, &new, &code("2"), &List::Front, &front)
        .await
        .unwrap();
    keeper()
        .keep_page(&mut node, &new, &List::Front)
        .await
        .unwrap();
    assert_eq!(at.kept(), [address(&new)].into());
}

#[tokio::test]
async fn a_visit_does_not_end_what_another_tab_just_kept() {
    let mut bad = vec![];
    for steps in 0..200 {
        let (at, board) = (Place::new().await, new_board());
        at.delegates.lock().unwrap().by_page = true;
        at.delegates.lock().unwrap().can_leave = true;
        let first = first_post(&member(1), "first", DATE, &["books"]);
        let (thread, shown) = page(&first, &[]);
        at.publish(&board, "2", &thread).await;
        // Kept once and let go of, as pages leave it.
        assert_eq!(at.keep(&board, &shown).await, done(0, 0, 0));
        at.let_go(&board, first.post_id()).await;
        let look = async {
            for _ in 0..steps {
                tokio::task::yield_now().await;
            }
            at.is_kept(&board, first.post_id()).await
        };
        let (ended, _) = tokio::join!(at.keep(&board, &shown), look);
        let noted = !at.delegates.lock().unwrap().notes.is_empty();
        if ended == done(0, 0, 0) && noted && at.kept().is_empty() {
            bad.push(steps);
        }
    }
    assert!(bad.is_empty(), "says kept, but not subscribed, at {bad:?}");
}

#[tokio::test]
async fn it_lets_go_of_a_thread_whose_box_is_gone() {
    let (at, board) = (Place::new().await, new_board());
    at.delegates.lock().unwrap().by_page = true;
    let (id, thread, shown) = with_six_files(&at);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
    // The node had no room, and nobody else has it.
    at.boxes.lock().unwrap().remove(board.thread(id).id());
    let mut last = Ok(());
    for _ in 0..4 {
        let mut node = at.connect().await;
        last = keeper()
            .let_go_of_chosen(&mut node, &board, &ThreadBox(id))
            .await;
    }
    assert_eq!(last, Ok(()));
    assert_eq!(at.is_kept(&board, id).await, Ok(false));
}

/// The tab closes while it lets go.
#[tokio::test]
async fn letting_go_that_is_interrupted_is_finished_and_not_undone() {
    let mut back = vec![];
    for n in 3..14 {
        let (at, board) = (Place::new().await, new_board());
        at.delegates.lock().unwrap().by_page = true;
        let (id, thread, shown) = with_six_files(&at);
        at.publish(&board, "2", &thread).await;
        assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
        {
            let mut known = at.delegates.lock().unwrap();
            (known.requests, known.breaks_at) = (0, Some(n));
        }
        let mut node = at.connect().await;
        let ended = keeper()
            .let_go_of_chosen(&mut node, &board, &ThreadBox(id))
            .await;
        assert!(ended.is_err());
        at.delegates.lock().unwrap().breaks_at = None;
        if at.visit(&board, &shown).await != Ok(None) || !at.is_noteless() {
            back.push(n);
        }
    }
    assert!(back.is_empty(), "{back:?}");
}

/// One tab starts an update after the other has begun to let go, and closes.
#[tokio::test]
async fn a_tab_that_closes_leaves_no_file_that_no_note_knows() {
    let mut bad = vec![];
    for start in 1..30 {
        for steps in (0..400).step_by(10) {
            let (at, board) = (Place::new().await, new_board());
            at.delegates.lock().unwrap().by_page = true;
            at.delegates.lock().unwrap().can_leave = true;
            let (id, thread, shown) = with_six_files(&at);
            at.publish(&board, "2", &thread).await;
            assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
            at.delegates.lock().unwrap().requests = 0;
            let over = Mutex::new(false);
            let first = async {
                at.let_go(&board, id).await;
                *over.lock().unwrap() = true;
            };
            let second = async {
                while at.delegates.lock().unwrap().requests < start && !*over.lock().unwrap() {
                    tokio::task::yield_now().await;
                }
                let closes = async {
                    for _ in 0..steps {
                        tokio::task::yield_now().await;
                    }
                };
                tokio::select! {
                    _ = at.visit(&board, &shown) => {}
                    () = closes => {}
                }
            };
            tokio::join!(first, second);
            for _ in 0..200 {
                tokio::task::yield_now().await;
            }
            if at.is_kept(&board, id).await == Ok(false) && !at.kept().is_empty() {
                bad.push((start, steps, at.kept().len()));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "(start, steps, boxes left): {:?}",
        &bad[..bad.len().min(8)]
    );
}

/// A line to the node that stands still after so many requests, until the gate opens. As a tab in the background.
async fn stands_still(
    node: &str,
    after: usize,
    gate: Arc<tokio::sync::Notify>,
    reached: Arc<tokio::sync::Notify>,
) -> Node {
    use futures::{SinkExt, StreamExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let to = node.replace("http", "ws");
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut client = tokio_tungstenite::accept_async(socket).await.unwrap();
        let (mut node, _) = tokio_tungstenite::connect_async(to).await.unwrap();
        let mut seen = 0;
        while let Some(Ok(message)) = client.next().await {
            if !message.is_binary() {
                continue;
            }
            if seen == after {
                reached.notify_one();
                gate.notified().await;
            }
            seen += 1;
            node.send(message).await.unwrap();
            let Some(Ok(answer)) = node.next().await else {
                return;
            };
            client.send(answer).await.unwrap();
        }
    });
    Node::connect(&address).await.unwrap()
}

/// A slow visit checks the files that are kept already, while another tab lets go of the thread.
#[tokio::test]
async fn a_slow_visit_brings_nothing_back_that_no_note_knows() {
    let mut bad = vec![];
    for after in 1..12 {
        let (at, board) = (Place::new().await, new_board());
        at.delegates.lock().unwrap().by_page = true;
        at.delegates.lock().unwrap().can_leave = true;
        let (id, thread, shown) = with_six_files(&at);
        at.publish(&board, "2", &thread).await;
        assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
        let (gate, reached): (Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>) =
            Default::default();
        let mut node = stands_still(&at.server, after, gate.clone(), reached.clone()).await;
        let load = async |path, limit| at.load(path, limit).await;
        let ended = Mutex::new(None);
        let visit = async {
            let said = keeper()
                .keep_chosen(
                    &mut node,
                    &board,
                    &ThreadBox(id),
                    &files(&shown),
                    false,
                    &load,
                    |_| true,
                )
                .await;
            *ended.lock().unwrap() = Some(said);
            reached.notify_one();
        };
        let other = async {
            reached.notified().await;
            at.let_go(&board, id).await;
            gate.notify_one();
        };
        tokio::join!(visit, other);
        let kept = at.is_kept(&board, id).await;
        if !at.is_free() {
            bad.push((after, ended.into_inner().unwrap(), kept, at.kept().len()));
        }
    }
    assert!(
        bad.is_empty(),
        "(requests before, the visit says, is kept, boxes left): {bad:#?}"
    );
}

/// After a move that is not finished there are two notes. The tab closes while it lets go.
#[tokio::test]
async fn letting_go_of_two_notes_that_is_interrupted_is_not_undone() {
    let mut back = vec![];
    for n in 3..30 {
        let (at, old, new) = (Place::new().await, old_board(), new_board());
        at.delegates.lock().unwrap().by_page = true;
        let (id, whole, shown) = with_six_files(&at);
        at.publish(&old, "1", &whole).await;
        assert_eq!(at.keep(&old, &shown).await, done(6, 0, 6));
        // Only a part was carried, so both boxes are kept.
        let mut part = whole.clone();
        part.replies.pop_last();
        at.publish(&new, "2", &part).await;
        assert_eq!(at.keep(&new, &shown).await, done(6, 0, 6));
        {
            let mut known = at.delegates.lock().unwrap();
            (known.requests, known.breaks_at) = (0, Some(n));
        }
        let mut node = at.connect().await;
        let ended = keeper()
            .let_go_of_chosen(&mut node, &new, &ThreadBox(id))
            .await;
        at.delegates.lock().unwrap().breaks_at = None;
        if ended.is_ok() {
            break;
        }
        let said = at.visit(&new, &shown).await;
        if said != Ok(None) {
            back.push((n, said));
        }
    }
    assert!(back.is_empty(), "kept again: {back:#?}");
}

/// The same two notes, and nothing goes wrong. Both tries are on a connection of their own, as in the page.
#[tokio::test]
async fn letting_go_of_two_notes_works_the_first_time() {
    let (at, old, new) = (Place::new().await, old_board(), new_board());
    at.delegates.lock().unwrap().by_page = true;
    let (id, whole, shown) = with_six_files(&at);
    at.publish(&old, "1", &whole).await;
    assert_eq!(at.keep(&old, &shown).await, done(6, 0, 6));
    let mut part = whole.clone();
    part.replies.pop_last();
    at.publish(&new, "2", &part).await;
    assert_eq!(at.keep(&new, &shown).await, done(6, 0, 6));
    let first = keeper()
        .let_go_of_chosen(&mut at.connect().await, &new, &ThreadBox(id))
        .await;
    let second = keeper()
        .let_go_of_chosen(&mut at.connect().await, &new, &ThreadBox(id))
        .await;
    assert_eq!((first, second), (Ok(()), Ok(())));
}

/// A node refuses to write over a note that it cannot read.
#[tokio::test]
async fn a_damaged_note_does_not_stop_the_keeping_for_good() {
    let (at, board) = (Place::new().await, new_board());
    at.delegates.lock().unwrap().by_page = true;
    let (id, thread, shown) = with_six_files(&at);
    at.publish(&board, "2", &thread).await;
    assert_eq!(at.keep(&board, &shown).await, done(6, 0, 6));
    {
        let mut known = at.delegates.lock().unwrap();
        let thread = Some(*board.thread(id).id());
        let of_files = known.registered.iter().filter(|(_, of)| **of != thread);
        let file = of_files.map(|(key, _)| key.clone()).next().unwrap();
        known.notes.remove(&file);
        known.damaged.insert(file);
    }
    assert_eq!(at.visit(&board, &shown).await, done(5, 1, 6));
    assert!(at.visit(&board, &shown).await.is_err());
    assert_eq!(at.visit(&board, &shown).await, done(6, 0, 6));
    assert_eq!(at.is_kept(&board, id).await, Ok(true));
}

#[tokio::test]
async fn the_box_of_a_member_is_kept_without_the_threads_in_it_and_let_go_of() {
    let at = Place::new().await;
    let [old, new] = [
        old_board_with_profiles(),
        board_after(&old_board_with_profiles()),
    ];
    let place = ProfileBox(member(1).id());
    let address = |board: &Board| Id::new(**freechan_client::Place::address(&place, board).id());
    let thread = first_post(&member(1), "first", DATE, &["books"]).note();
    let held = ProfileState::from_change(DeltaPayload::Note(thread)).unwrap();
    let node = &mut at.connect().await;
    deliver(node, &old, &code2, &place, &held).await.unwrap();
    let load = async |_, _| panic!("it has no files");
    let keep = async |board: &Board, begin| {
        let mut node = at.connect().await;
        keeper()
            .keep_chosen(&mut node, board, &place, &[], begin, &load, |_| true)
            .await
    };
    let is_kept = async |board: &Board| {
        let mut node = at.connect().await;
        keeper().is_kept(&mut node, board, &place).await.unwrap()
    };
    // Nobody keeps it without a click.
    assert_eq!(keep(&old, false).await, Ok(None));
    assert!(!is_kept(&old).await);
    assert_eq!(keep(&old, true).await, done(0, 0, 0));
    assert!(is_kept(&old).await);
    assert_eq!(at.kept(), [address(&old)].into());

    // After a move, the older box goes once the new one has all of it, with a ban from since then.
    let front = IndexState {
        tags: Some(tag_list(&admin(), 1, &["books"])),
        moderation: Moderation::from_ban(ban(&admin(), member(9).id(), 1, "spam")),
        ..Default::default()
    };
    let code3 = async |p| Ok(code_of(p, "3"));
    deliver(node, &new, &code3, &List::Front, &front)
        .await
        .unwrap();
    let boxes = gather(node, &new, [place]).await.unwrap().remove(0);
    let (_, missing) = boxes.with_front(&new, &front).unwrap();
    deliver(node, &new, &code3, &place, &missing.unwrap())
        .await
        .unwrap();
    assert!(is_kept(&new).await);
    assert_eq!(keep(&new, false).await, done(0, 0, 0));
    assert_eq!(at.kept(), [address(&new)].into());

    keeper()
        .let_go_of_chosen(&mut at.connect().await, &new, &place)
        .await
        .unwrap();
    assert!(!is_kept(&new).await);
    assert_eq!(at.kept(), [].into());
}

fn old_board_with_profiles() -> Board {
    Board {
        contracts: contracts("2"),
        ..board()
    }
}

fn board_after(old: &Board) -> Board {
    Board {
        contracts: contracts("3"),
        earlier: vec![old.contracts.clone()],
        ..board()
    }
}
