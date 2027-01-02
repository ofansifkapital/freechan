//! Tests of links, of the text of posts, and of what a thread shows.

use freechan_client::*;
use freechan_common::v2::{CloseRecord, PostRef, PostV2, SigningBodyV2, TombstoneRecordV2};
use freechan_common::Sig;
use freechan_thread_shard::ThreadShardState;
use freechan_tools::testing::member;

fn nobody() -> Sig {
    Sig::new([0; 64])
}

fn id(byte: u8) -> Id {
    Id::new([byte; 32])
}

fn at(thread: u8, post: u8) -> PostRef {
    PostRef {
        post_id: id(post),
        thread_id: id(thread),
    }
}

fn post(text: &str, timestamp: i64, title: Option<&str>, post_refs: &[PostRef]) -> PostV2 {
    PostV2 {
        body: SigningBodyV2 {
            thread_id: None,
            issuer: id(6),
            author: id(7),
            timestamp,
            content: text.into(),
            title: title.map(Into::into),
            tags: vec![],
            nickname: None,
            attachment: None,
            post_refs: post_refs.to_vec(),
        },
        signature: nobody(),
        credential: member(7).credential,
    }
}

/// Thread 1, with replies 3, 2 and 4 in the order of their dates. Reply 4 quotes the
/// first post and reply 3.
fn thread() -> ThreadShardState {
    let mut thread = ThreadShardState {
        op: Some(post("first", 10, Some("Title"), &[])),
        ..Default::default()
    };
    thread.replies.insert(id(2), post("two", 30, None, &[]));
    thread.replies.insert(id(3), post("three", 20, None, &[]));
    let quotes = [at(1, 1), at(1, 3)];
    let four = post(">>01010101 yes", 40, None, &quotes);
    thread.replies.insert(id(4), four);
    thread
}

fn hide(thread: &mut ThreadShardState, post: u8) {
    let record = TombstoneRecordV2 {
        post_id: id(post),
        timestamp: 0,
        reason: "spam".into(),
        signature: nobody(),
    };
    thread.moderation.hidden.insert(id(post), record);
}

fn quoted_by(page: &ThreadPage, place: usize) -> Vec<PostRef> {
    page.posts[place].quoted_by.clone()
}

#[test]
fn posts_come_by_date_after_the_first_one() {
    let page = thread_page(id(1), &thread(), &Weights::default()).unwrap();
    let order: Vec<_> = page.posts.iter().map(|p| p.at.post_id[0]).collect();
    assert_eq!(order, [1, 3, 2, 4]);
    assert_eq!((page.title.as_deref(), page.over), (Some("Title"), None));
    assert_eq!(
        thread_page(id(1), &ThreadShardState::default(), &Weights::default()),
        None
    );
}

#[test]
fn a_post_lists_the_posts_that_quote_it() {
    let mut thread = thread();
    let mut quoting = post(">>03030303", 35, None, &[at(1, 3)]);
    quoting.body.thread_id = Some(id(8));
    thread.quotes.insert(id(9), quoting.note());
    let page = thread_page(id(1), &thread, &Weights::default()).unwrap();
    assert_eq!(quoted_by(&page, 0), [at(1, 4)]);
    assert_eq!(quoted_by(&page, 1), [at(8, 9), at(1, 4)]);
    assert_eq!(quoted_by(&page, 2), []);
}

#[test]
fn a_hidden_post_leaves_only_its_place_and_the_reason() {
    let mut thread = thread();
    thread.replies.get_mut(&id(4)).unwrap().body.nickname = Some("rude".into());
    hide(&mut thread, 4);
    let page = thread_page(id(1), &thread, &Weights::default()).unwrap();
    assert_eq!(page.posts[3].body, Body::Hidden("spam".into()));
    assert_eq!(page.posts[3].author.nickname, None);
    assert_eq!(quoted_by(&page, 0), []);
    assert_eq!(page.title.as_deref(), Some("Title"));
    thread.op.as_mut().unwrap().body.tags = vec!["bad".into()];
    hide(&mut thread, 1);
    let page = thread_page(id(1), &thread, &Weights::default()).unwrap();
    assert_eq!(page.posts[0].body, Body::Hidden("spam".into()));
    assert_eq!((page.title, page.tags), (None, vec![]));
}

#[test]
fn a_full_or_closed_thread_says_so() {
    let mut thread = thread();
    let over = |thread: &ThreadShardState| {
        let page = thread_page(id(1), thread, &Weights::default());
        page.unwrap().over.unwrap_or_default()
    };
    let reply = thread.replies.values().next().unwrap().clone();
    for n in 0u16.. {
        if thread.replies.len() == 498 {
            break;
        }
        let mut id = Id::new([99; 32]);
        id[..2].copy_from_slice(&n.to_le_bytes());
        thread.replies.insert(id, reply.clone());
    }
    assert_eq!(over(&thread), "");
    thread.replies.insert(Id::new([100; 32]), reply);
    assert!(over(&thread).contains("full"));
    thread.closed = Some(CloseRecord {
        thread_id: id(1),
        kept: Default::default(),
        timestamp: 0,
        signature: nobody(),
    });
    assert!(over(&thread).contains("closed"));
}

fn list(list: List, page: usize) -> Route {
    Route::List { list, page }
}

#[test]
fn links_lead_back_to_the_same_place() {
    for route in [
        Route::FRONT,
        list(List::Front, 12),
        list(List::Tag("two-words".into()), 1),
        list(List::Tag("page".into()), 3),
        Route::New,
        Route::Thread {
            thread: id(0xab),
            post: None,
        },
        Route::to_post(&at(1, 0xcd)),
    ] {
        assert_eq!(Route::parse(&route.to_string()), Some(route));
    }
    assert_eq!(Route::parse(""), Some(Route::FRONT));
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
        "#/t/Two words",
        "#/t/",
        "#/archive/2026-12",
        "#/new/page/2",
        &format!("#/p/{id}/page/2"),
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

/// Each member may send 100 posts of 16 KB. Before, one such post took over a second.
#[test]
fn a_line_becomes_a_quote_that_names_the_same_posts() {
    let known = [at(5, 0xab), at(1, 0xcd)];
    let (ab, cd) = ("ab".repeat(8), "cd".repeat(8));
    for (line, quoted) in [
        ("A line.  ", "> A line.  \n"),
        ("> a quote", "> > a quote\n"),
        (
            ">>abababab and >>cdcdcdcd",
            &format!("> >>{ab} and >>{cd}\n"),
        ),
        // It means no post, or not the whole number is selected.
        (">>12345678 >>ababab", "> >>12345678 >>ababab\n"),
        // A form would begin a new line there.
        ("Hello\rI agree", "> Hello I agree\n"),
    ] {
        assert_eq!(quote(line, &known), quoted);
    }
}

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
