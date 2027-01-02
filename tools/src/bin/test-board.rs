//! Fills a test board. `tools/test-board.sh` runs this.
//!
//! Every third thread has a picture, and a thread has 0 to 24 replies. The first member has a
//! nickname. Some threads are special, for the browser tests:
//!
//! - 1: each third reply quotes the one before it. The first reply, with a nickname and a
//!   picture, is hidden, and the second quotes it.
//! - 2: it is closed.
//! - 3: its picture is not the one that the post promises.
//! - 4: its first reply quotes thread 6, which has a picture, and a post that never was; its
//!   second is long, and its third quotes the second.
//! - 7: its first reply has three votes for it, which weigh 4, and its second five against it. The
//!   vote of the second member weighs 2.
//! - 8: every reply is 16,000 empty lines.
//! - 9: it has a video, under a name that our webUI does not give. 12: its picture moves.
//! - 15: it has only a link to a file that a board does not show. 18: the same file, but its
//!   post has a preview. 21: its preview is not the one that the post promises.
//! - 24: it claims to have the picture of thread 6, but links to something else. 27: its preview
//!   has 3 MB.
//! - 39: it is full.
//!
//! The box of the second member remembers a thread and a reply that the front page does not have, and nobody
//! has the threads any more.
//!
//! The file `links` in the folder of the board has a line for each thread, from 0 on.

use freechan_client::{contract, send_file, short, Board, List, Member, Node, Route};
use freechan_common::{ssh::midnight, v2::*, Id};
use freechan_index::{IndexContract, Page};
use freechan_profile::ProfileContract;
use freechan_reputation::ReputationContract;
use freechan_thread_shard::{ThreadShard, ThreadShardState, MAX_POSTS};
use freechan_tools::{agent::Agent, *};
use std::{collections::BTreeMap, path::Path};

const FILES: [(&str, &[u8]); 7] = [
    ("image.avif", include_bytes!("../../pictures/1.avif")),
    ("image.avif", include_bytes!("../../pictures/2.avif")),
    ("image.avif", include_bytes!("../../pictures/3.avif")),
    ("clip.webm", include_bytes!("../../pictures/video.webm")),
    ("image.avif", include_bytes!("../../pictures/moving.avif")),
    (
        "forbidden.webm",
        include_bytes!("../../pictures/forbidden.webm"),
    ),
    (
        "preview.webp",
        include_bytes!("../../pictures/preview.webp"),
    ),
];
const TAGS: [&str; 5] = ["general", "books", "craft", "music", "empty"];
const TEXTS: [&str; 8] = [
    "The heater in my workshop gave out in the first cold week. Instead of buying a new one I took it apart, and found a single burnt contact. It took an afternoon and cost nothing. I would like to hear what others have brought back to life.",
    "Pick one long novel and read it with us, fifty pages a week.\n\nI suggest we start with something that none of us has finished before.",
    "> fifty pages a week\nThat is a lot. Could we do thirty?",
    "Mostly my patience.",
    "Příliš žluťoučký kůň úpěl ďábelské ódy. Zażółć gęślą jaźń. İıŞşĞğ עברית 日本語",
    "See https://example.org/a?b=1&c=2 for the drawings.",
    "<script>document.title='broken in'</script><img src=x onerror=\"document.title='broken in'\"> javascript:alert(1)",
    "Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichenverleihungsurkundenausstellungsdatumsstempelkissenfarbe",
];
const TITLES: [&str; 6] = [
    "What did you repair this winter?",
    "Reading thread: long novels",
    "Maps drawn by hand",
    "A question about sourdough",
    "Žluťoučký kůň",
    "<b>Not bold</b> & \"quoted\"",
];

/// One thread, ready to send.
struct Made {
    params: Vec<u8>,
    state: Vec<u8>,
    first: Note,
    /// For the lists.
    notes: Vec<DeltaPayload>,
}

fn thread(
    t: usize,
    now: i64,
    admin: &Agent,
    members: &[Member],
    banned: &Member,
    files: &[File],
    board: &Board,
) -> Made {
    let first = first_post(t, now, members, files);
    let mut body = first.body.clone();
    let started = body.timestamp;
    let id = first.post_id();
    let note = first.note();
    let mut notes = vec![DeltaPayload::Note(note.clone())];
    let mut posts = vec![DeltaPayload::Post(first)];
    let mut replies = vec![];
    (body.thread_id, body.title) = (Some(id), None);
    body.tags.clear();
    let replies_wanted = match t {
        39 => MAX_POSTS - 1,
        _ => t * 7 % 25,
    };
    for r in 0..replies_wanted {
        let author = &members[(t + r + 1) % members.len()];
        body.nickname = nickname(author, members);
        body.timestamp = started + 120 * (r as i64 + 1);
        body.content = TEXTS[(t + r + 3) % TEXTS.len()].into();
        body.post_refs.clear();
        body.attachment = None;
        let here = |post_id| PostRef {
            post_id,
            thread_id: id,
        };
        match (t, r) {
            (1, 0) => {
                body.nickname = Some("rude".into());
                body.attachment = attachment(6, files);
            }
            (1, 1) | (4, 2) => {
                body.post_refs = vec![here(replies[r - 1])];
                body.content = format!(">>{}", short(&replies[r - 1]));
            }
            (1, _) if r % 3 == 2 => {
                body.post_refs = vec![here(replies[r - 1])];
                body.content = format!(">>{}\n> a quote\nAn answer.", short(&replies[r - 1]));
            }
            (4, 0) => {
                let thread_id = first_post(6, now, members, files).post_id();
                let quote = |post_id| PostRef { post_id, thread_id };
                body.post_refs = vec![quote(thread_id), quote(Id::default())];
                body.content = format!(">>{} and >>00000000", short(&thread_id));
            }
            (8, _) => body.content = "\n".repeat(16_000),
            (4, 1) => body.content = "A long post.\n".repeat(60),
            _ => {}
        }
        let reply = author.write(body.clone());
        replies.push(reply.post_id());
        notes.push(DeltaPayload::Note(reply.note()));
        posts.push(DeltaPayload::Post(reply));
    }
    if t == 1 {
        let hidden = DeltaPayload::Tombstone(hide(admin, replies[0], 0, "a test"));
        posts.push(hidden.clone());
        notes.push(hidden);
    }
    if t == 5 {
        // The ban did not reach this thread.
        (body.author, body.issuer) = (banned.id(), banned.issuer);
        body.content = "From a banned member.".into();
        posts.push(DeltaPayload::Post(banned.write(body.clone())));
    }
    if t == 7 {
        for (i, by) in members.iter().enumerate() {
            let mut votes = BTreeMap::new();
            if (1..4).contains(&i) {
                votes.insert(replies[0], true);
            }
            if (2..7).contains(&i) {
                votes.insert(replies[1], false);
            }
            posts.push(DeltaPayload::Ballot(by.ballot(
                Some(&id),
                votes,
                now * 1000,
            )));
        }
    }
    if t == 2 {
        posts.push(DeltaPayload::CloseThread(close(admin, &id, now, &replies)));
    }
    let params = board.thread_params(id);
    let state = apply::<ThreadShard>(&params, posts).expect("an allowed thread");
    Made {
        params: pack(&params),
        state,
        first: note,
        notes,
    }
}

fn nickname(member: &Member, members: &[Member]) -> Option<String> {
    (member.id() == members[0].id()).then(|| "first_member".into())
}

fn attachment(t: usize, files: &[File]) -> Option<Attachment> {
    let file = match t {
        9 => 3,
        12 => 4,
        15 | 18 => 5,
        _ if t.is_multiple_of(3) => t / 3 % 3,
        _ => return None,
    };
    let (mut file, mut preview) = (files[file].clone(), files[6].clone());
    match t {
        3 => file.hash = Id::default(),
        21 => preview.hash = Id::default(),
        24 => (file.address, file.name) = (preview.address, preview.name.clone()),
        27 => preview = files[7].clone(),
        _ => {}
    }
    Some(Attachment {
        file,
        preview: (t != 15).then_some(preview),
    })
}

fn first_post(t: usize, now: i64, members: &[Member], files: &[File]) -> PostV2 {
    let tags = TAGS[..4].iter().skip(t % 4).take(1 + t % 3);
    let author = &members[t % members.len()];
    author.write(SigningBodyV2 {
        thread_id: None,
        issuer: author.issuer,
        author: author.id(),
        nickname: nickname(author, members),
        timestamp: now - 3600 * (t as i64 * 7 + 1),
        content: TEXTS[t % TEXTS.len()].into(),
        title: Some(TITLES[t % TITLES.len()].into()),
        tags: tags.map(|t| t.to_string()).collect(),
        attachment: attachment(t, files),
        post_refs: vec![],
    })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, threads] = &args[..] else {
        return Err("usage: test-board <folder of the board> <number of threads>".into());
    };
    let folder = Path::new(folder);
    let threads: usize = threads.parse()?;
    let now = now();
    let code = |name: &str| std::fs::read(folder.join("contracts").join(name));
    let (index_code, thread_code) = (code("index.wasm")?, code("thread.wasm")?);
    let settings = folder.join("board.json");
    let board = Board::from_json(&std::fs::read_to_string(&settings)?)?;
    let (admin, issuer) = (
        Agent::open(folder, "admin")?,
        Agent::open(folder, "issuer")?,
    );
    let approved = board.issuers.first().ok_or("approve the issuer first")?;
    let admit = || {
        admit(
            board.admin,
            &issuer,
            &approved.approval,
            new_key(),
            midnight(now),
        )
    };
    let members: Vec<Member> = (0..10).map(|_| admit()).collect();
    let banned = admit();

    let node = std::fs::read_to_string(folder.join("node"))?;
    let mut node = Node::connect(&format!("http://{node}")).await?;
    let mut files = Vec::new();
    for (name, file) in FILES {
        files.push(send_file(&mut node, file, name).await?);
    }
    let mut heavy = FILES[6].1.to_vec();
    heavy.resize(3 << 20, 0);
    files.push(send_file(&mut node, &heavy, FILES[6].0).await?);

    // Only the box of the second member has these.
    let (second, nobody) = (&members[1], Id::new([0x11; 32]));
    let mut old = first_post(threads + 10 - threads % 10 + 1, now, &members, &files).body;
    old.title = Some("A forgotten thread".into());
    let first = second.write(old.clone());
    (old.thread_id, old.title, old.tags) = (Some(nobody), None, vec![]);
    old.attachment = None;
    let [reply, hidden] = ["A forgotten reply.", "A hidden reply."].map(|text| {
        old.content = text.into();
        second.write(old.clone())
    });
    let old = [first, reply, hidden];

    let mut lists = vec![(
        List::Front,
        vec![
            DeltaPayload::Tags(tag_list(&admin, now, &TAGS)),
            DeltaPayload::Ban(ban(&admin, banned.id(), now, "a test")),
            DeltaPayload::Tombstone(hide(&admin, old[2].post_id(), now, "a test")),
        ],
    )];
    lists.extend(TAGS.map(|tag| (List::Tag(tag.into()), vec![])));
    let make = |t| thread(t, now, &admin, &members, &banned, &files, &board);
    let workers = std::thread::available_parallelism()?.get();
    let made: Vec<_> = std::thread::scope(|scope| {
        let part = |w| scope.spawn(move || (w..threads).step_by(workers).map(make).collect());
        let parts: Vec<_> = (0..workers).map(part).collect();
        let done = parts
            .into_iter()
            .map(|p| p.join().expect("a thread could not be made"));
        done.flat_map(|part: Vec<Made>| part).collect()
    });
    let link = |t| {
        let thread = first_post(t, now, &members, &files).post_id();
        format!("{}\n", Route::Thread { thread, post: None })
    };
    let links: String = (0..threads).map(link).collect();
    std::fs::write(folder.join("links"), links)?;
    for thread in made {
        let first = &thread.first.head;
        for (list, notes) in &mut lists {
            match list {
                List::Tag(tag) if !first.tags.contains(tag) => {}
                _ => notes.extend(thread.notes.clone()),
            }
        }
        node.put(contract(&thread_code, thread.params), thread.state)
            .await?;
    }
    // Anyone can make a box without contents. It must not stop a client that comes across it.
    let empty = pack(&board.thread_params(nobody));
    node.put(contract(&thread_code, empty), vec![]).await?;
    let held: Option<ThreadShardState> = node.read(board.thread(nobody).id()).await?;
    assert_eq!(held, None);
    for (list, notes) in lists.into_iter().filter(|(_, notes)| !notes.is_empty()) {
        let params = board.index_params(list.page());
        let state = apply::<IndexContract>(&params, notes)?;
        if params.page == Page::Front {
            println!("front page: {} bytes", state.len());
        }
        node.put(contract(&index_code, pack(&params)), state)
            .await?;
    }
    let likes = members[3..9].iter().map(|by| {
        let lines = [(members[1].id(), (1, 0))].into();
        DeltaPayload::Opinions(by.ballot(None, lines, now * 1000))
    });
    let params = board.reputation_params();
    let state = apply::<ReputationContract>(&params, likes.collect())?;
    let reputation_code = code("reputation.wasm")?;
    node.put(contract(&reputation_code, pack(&params)), state)
        .await?;
    let notes = old.map(|post| DeltaPayload::Note(post.note()));
    let params = board.profile_params(second.id());
    let state = apply::<ProfileContract>(&params, notes.into())?;
    node.put(contract(&code("profile.wasm")?, pack(&params)), state)
        .await?;
    std::fs::write(folder.join("member.key"), members[0].export())?;
    std::fs::write(folder.join("second.key"), members[1].export())?;
    Ok(())
}
