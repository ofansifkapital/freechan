//! Keeping threads, their files, and the pages that everyone keeps.

mod node;

use freechan_client::*;
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::{hide, tag_list, testing::*};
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

    async fn keep(&self, board: &Board, page: &ThreadPage) -> Result<Option<Progress>, String> {
        let (mut node, thread) = (self.connect().await, page.posts[0].at.thread_id);
        let load = async |path, limit| self.load(path, limit).await;
        keeper()
            .keep_thread(&mut node, board, thread, page, &load, |_| true)
            .await
    }

    async fn is_kept(&self, board: &Board, thread: Id) -> Result<bool, String> {
        keeper()
            .is_kept(&mut self.connect().await, board, thread)
            .await
    }

    async fn let_go(&self, board: &Board, thread: Id) {
        let mut node = self.connect().await;
        keeper()
            .let_go_of_thread(&mut node, board, thread)
            .await
            .unwrap();
    }

    /// The boxes that the node keeps.
    fn kept(&self) -> BTreeSet<Id> {
        let all = self.delegates.lock().unwrap();
        let boxes = all.registered.values().flatten();
        boxes.map(|address| Id::new(**address)).collect()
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
    // It reads the notes of two boxes and writes its own, twice. It asks for no file.
    assert_eq!(at.delegates.lock().unwrap().requests - before, 4);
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
    let first = first_post(&member(1), "first", DATE, &["books"]);
    let mut posts = vec![];
    for i in 0..6 {
        let file = at.file(&avif(i), "image.avif", true);
        let post = reply(&member(2), first.post_id(), "a", DATE + i as i64);
        posts.push(with(post, 2, &file, None));
    }
    let (thread, shown) = page(&first, &posts.iter().collect::<Vec<_>>());
    at.publish(&board, "2", &thread).await;
    let count = Mutex::new(0);
    let load = async |path, limit| {
        *count.lock().unwrap() += 1;
        if *count.lock().unwrap() == 6 {
            at.let_go(&board, first.post_id()).await;
        }
        at.load(path, limit).await
    };
    let mut node = at.connect().await;
    let id = first.post_id();
    let ended = keeper()
        .keep_thread(&mut node, &board, id, &shown, &load, |_| true)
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
    for i in 0..9 {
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
        .keep_thread(&mut node, &board, id, &shown, &load, say)
        .await;
    assert_eq!(ended, Ok(None));
    assert_eq!(at.kept().len(), 5);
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
