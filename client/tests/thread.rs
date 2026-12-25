//! Tests of links, of the text of posts, and of what a thread shows.

use ed25519_dalek::Signature;
use freechan_client::*;
use freechan_common::v2::{
    CloseRecord, PostRef, PostV2, QuoteAttestation, SigningBodyV2, TombstoneRecordV2,
};
use freechan_common::SkeletonKeyCredential;
use freechan_thread_shard::ThreadShardState;

fn nobody() -> Signature {
    Signature::from_bytes(&[0; 64])
}

fn credential() -> SkeletonKeyCredential {
    SkeletonKeyCredential {
        body: String::new(),
        signature_b64: String::new(),
    }
}

fn at(thread: u8, post: u8) -> PostRef {
    PostRef {
        post_id: [post; 32],
        thread_id: [thread; 32],
    }
}

fn post(text: &str, timestamp: i64, title: Option<&str>, post_refs: &[PostRef]) -> PostV2 {
    PostV2 {
        body: SigningBodyV2 {
            thread_id: None,
            author: [7; 32],
            author_name: None,
            timestamp,
            content: text.into(),
            title: title.map(Into::into),
            tags: vec![],
            media: None,
            post_refs: post_refs.to_vec(),
        },
        signature: nobody(),
        credential: credential(),
    }
}

/// Thread 1, with replies 3, 2 and 4 in the order of their dates. Reply 4 quotes the
/// first post and reply 3.
fn thread() -> ThreadShardState {
    let mut thread = ThreadShardState {
        op: Some(post("first", 10, Some("Title"), &[])),
        ..Default::default()
    };
    thread.replies.insert([2; 32], post("two", 30, None, &[]));
    thread.replies.insert([3; 32], post("three", 20, None, &[]));
    let quotes = [at(1, 1), at(1, 3)];
    let four = post(">>01010101 yes", 40, None, &quotes);
    thread.replies.insert([4; 32], four);
    thread
}

fn hide(thread: &mut ThreadShardState, post: u8) {
    let record = TombstoneRecordV2 {
        post_id: [post; 32],
        timestamp: 0,
        reason: "spam".into(),
        signature: nobody(),
    };
    thread.tombstones.insert([post; 32], record);
}

fn quoted_by(page: &ThreadPage, place: usize) -> Vec<PostRef> {
    page.posts[place].quoted_by.clone()
}

#[test]
fn posts_come_by_date_after_the_first_one() {
    let page = thread_page([1; 32], &thread()).unwrap();
    let order: Vec<_> = page.posts.iter().map(|p| p.at.post_id[0]).collect();
    assert_eq!(order, [1, 3, 2, 4]);
    assert_eq!((page.title.as_deref(), page.closed), (Some("Title"), false));
    assert_eq!(thread_page([1; 32], &ThreadShardState::default()), None);
}

#[test]
fn a_post_lists_the_posts_that_quote_it() {
    let mut thread = thread();
    let quote = QuoteAttestation {
        source_post_id: [9; 32],
        source_thread_id: [8; 32],
        target_post_id: [3; 32],
        author: [7; 32],
        timestamp: 35,
        signature: nobody(),
        credential: credential(),
    };
    thread.quotes.insert(([3; 32], [9; 32], [7; 32]), quote);
    let page = thread_page([1; 32], &thread).unwrap();
    assert_eq!(quoted_by(&page, 0), [at(1, 4)]);
    assert_eq!(quoted_by(&page, 1), [at(8, 9), at(1, 4)]);
    assert_eq!(quoted_by(&page, 2), []);
}

#[test]
fn a_hidden_post_leaves_only_its_place_and_the_reason() {
    let mut thread = thread();
    hide(&mut thread, 4);
    let page = thread_page([1; 32], &thread).unwrap();
    assert_eq!(page.posts[3].body, Body::Hidden("spam".into()));
    assert_eq!(quoted_by(&page, 0), []);
    assert_eq!(page.title.as_deref(), Some("Title"));
    thread.op.as_mut().unwrap().body.tags = vec!["bad".into()];
    hide(&mut thread, 1);
    let page = thread_page([1; 32], &thread).unwrap();
    assert_eq!(page.posts[0].body, Body::Hidden("spam".into()));
    assert_eq!((page.title, page.tags), (None, vec![]));
}

#[test]
fn a_closed_thread_says_so() {
    let mut thread = thread();
    thread.closed = Some(CloseRecord {
        kept: Default::default(),
        timestamp: 0,
        signature: nobody(),
    });
    assert!(thread_page([1; 32], &thread).unwrap().closed);
}

#[test]
fn links_lead_back_to_the_same_place() {
    for route in [
        Route::Front { page: 1 },
        Route::Front { page: 12 },
        Route::Thread {
            thread: [0xab; 32],
            post: None,
        },
        Route::to_post(&at(1, 0xcd)),
    ] {
        assert_eq!(Route::parse(&route.to_string()), Some(route));
    }
    assert_eq!(Route::parse(""), Some(Route::Front { page: 1 }));
    let link = Route::to_post(&at(1, 0xcd)).to_string();
    assert_eq!(link, format!("#/p/{}/cdcdcdcdcdcdcdcd", "01".repeat(32)));
}

#[test]
fn a_broken_link_leads_nowhere() {
    let id = "01".repeat(32);
    for link in [
        "#/p/1a2b3c4d",
        "#/page/0",
        "#/page/x",
        "#/nothing",
        &format!("#/p/{id}/1a2b3c4d"),
        &format!("#/p/{id}/1a2b3c4d1a2b3c4d/more"),
        &format!("#/p/+{}", &id[1..]),
        &format!("#/p/ş{}", &id[2..]),
    ] {
        assert_eq!(Route::parse(link), None, "{link}");
    }
}

#[test]
fn text_becomes_quotes_and_links() {
    use Piece::*;
    let known = [at(5, 0xab), at(1, 0xcd)];
    let read = |text: &str| read_text(text, &known);
    let line = |quote, pieces: &[Piece]| TextLine {
        quote,
        pieces: pieces.to_vec(),
    };
    let text = |t: &str| Text(t.into());
    let web = |t: &str| Web(t.into());
    let post = |t: &str, at| Post(t.into(), at);

    assert_eq!(
        read("> said\n\nplain čaj"),
        [
            line(true, &[text("> said")]),
            line(false, &[]),
            line(false, &[text("plain čaj")]),
        ]
    );
    assert_eq!(
        read("see >>abababab, not >>12345678 or >>abab"),
        [line(
            false,
            &[
                text("see "),
                post(">>abababab", at(5, 0xab)),
                text(", not >>12345678 or >>abab"),
            ]
        )]
    );
    assert_eq!(
        read(">>cdcdcdcdcd"),
        [line(false, &[post(">>cdcdcdcdcd", at(1, 0xcd))])]
    );
    assert_eq!(
        read("(https://a.org/x_(y)?z=1&b). http://b.org/ç!"),
        [line(
            false,
            &[
                text("("),
                web("https://a.org/x_(y)?z=1&b"),
                text("). "),
                web("http://b.org/ç"),
                text("!"),
            ]
        )]
    );
    for harmless in [
        "javascript:alert(1)",
        "data:text/html,x",
        "https://",
        "ftp://a.org",
        "HTTPS://a.org",
    ] {
        assert_eq!(read(harmless), [line(false, &[text(harmless)])]);
    }
    assert_eq!(
        read("https://a.org/\"><script>")[0].pieces[0],
        web("https://a.org/")
    );
}

#[test]
fn nobody_can_make_a_post_quote_another_in_its_own_thread() {
    let mut thread = thread();
    let quote = QuoteAttestation {
        source_post_id: [2; 32],
        source_thread_id: [1; 32],
        target_post_id: [3; 32],
        author: [9; 32],
        timestamp: 35,
        signature: nobody(),
        credential: credential(),
    };
    thread.quotes.insert(([3; 32], [2; 32], [9; 32]), quote);
    let page = thread_page([1; 32], &thread).unwrap();
    assert_eq!(quoted_by(&page, 1), [at(1, 4)]);
}

/// Each member may send 100 posts of 16 KB. Before, one such post took over a second.
#[test]
fn no_text_takes_long_to_read() {
    let known: Vec<_> = (0..=255).map(|post| at(1, post)).collect();
    let start = std::time::Instant::now();
    for text in [
        "http://a".to_string() + &")".repeat(16_000),
        "http://a".to_string() + &"(".repeat(8_000) + &")".repeat(8_000),
        ">>12345678 ".repeat(1_500),
        ">".repeat(16_000),
        "http://".repeat(2_300),
        "\n".repeat(16_000),
    ] {
        for _ in 0..20 {
            read_text(&text, &known);
        }
    }
    let took = start.elapsed();
    assert!(took.as_millis() < 1000, "{took:?}");
}

#[test]
fn an_address_ends_where_it_would_show_something_else() {
    for trick in ["\u{202e}", "\u{2066}", "\u{200f}", "\u{7}"] {
        let line = &read_text(&format!("https://a.org/x{trick}gro.b"), &[])[0];
        assert_eq!(line.pieces[0], Piece::Web("https://a.org/x".into()));
    }
}
