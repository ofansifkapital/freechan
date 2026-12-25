//! Fills a test board, with new throwaway keys, and writes its settings to a file.

use ed25519_dalek::{Signature, Signer, SigningKey};
use freechan_client::{cbor, Board, Id, Node};
use freechan_common::v2::*;
use freechan_index::{tag_body, AddTag, DeltaWrap, IndexContract, ModeDelta};
use freechan_thread_shard::ThreadShard;
use freechan_tools::*;
use freenet_stdlib::prelude::ContractCode;

const PICTURES: [&[u8]; 3] = [
    include_bytes!("../../pictures/1.avif"),
    include_bytes!("../../pictures/2.avif"),
    include_bytes!("../../pictures/3.avif"),
];
const TAGS: [&str; 5] = ["general", "books", "craft", "music", "empty"];
const TEXTS: [&str; 8] = [
    "The heater in my workshop gave out in the first cold week. Instead of buying a new one I took it apart, and found a single burnt contact. It took an afternoon and cost nothing. I would like to hear what others have brought back to life.",
    "Pick one long novel and read it with us, fifty pages a week.\n\nI suggest we start with something that none of us has finished before.",
    "> fifty pages a week\nThat is a lot. Could we do thirty?",
    "Mostly my patience.",
    "Şişli'de yağmur, İzmir'de güneş. Ağaçların gölgesi ığıl ığıl akan suya düşüyor.",
    "See https://example.org/a?b=1&c=2 for the drawings.",
    "<script>document.title='broken in'</script><img src=x onerror=\"document.title='broken in'\"> javascript:alert(1)",
    "Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichenverleihungsurkundenausstellungsdatumsstempelkissenfarbe",
];
const TITLES: [&str; 6] = [
    "What did you repair this winter?",
    "Reading thread: long novels",
    "Maps drawn by hand",
    "A question about sourdough",
    "Eski haritalar",
    "<b>Not bold</b> & \"quoted\"",
];

struct Member {
    key: SigningKey,
    credential: freechan_common::SkeletonKeyCredential,
}

impl Member {
    fn post(&self, mut body: SigningBodyV2) -> PostV2 {
        body.author = public(&self.key);
        PostV2 {
            signature: self.key.sign(&body.signing_bytes()),
            credential: self.credential.clone(),
            body,
        }
    }

    fn note(&self, thread_id: Id, post: &PostV2) -> PostNotice {
        let mut note = PostNotice {
            thread_id,
            reply_post_id: post.post_id(),
            author: public(&self.key),
            ts: post.body.timestamp,
            action: if post.is_op() {
                NoticeAction::Op
            } else {
                NoticeAction::Reply
            },
            preview: start_of(&post.body.content),
            signature: Signature::from_bytes(&[0; 64]),
        };
        note.signature = self.key.sign(&note.signing_bytes());
        note
    }

    fn register(&self, first: &PostV2) -> RegisterThread {
        let mut thread = RegisterThread {
            thread_id: first.post_id(),
            title: first.body.title.clone().unwrap(),
            tags: first.body.tags.clone(),
            excerpt: start_of(&first.body.content),
            thumb: first.body.media.map(|m| m.media_key),
            thumb_hash: first.body.media.map(|m| m.image_hash),
            author: public(&self.key),
            ts: first.body.timestamp,
            signature: Signature::from_bytes(&[0; 64]),
        };
        thread.signature = self.key.sign(&thread.signing_bytes());
        thread
    }
}

/// At most 200 bytes and "...", without cutting a letter in two.
fn start_of(text: &str) -> String {
    let start = &text[..text.floor_char_boundary(200)];
    let more = if start.len() < text.len() { " ..." } else { "" };
    format!("{start}{more}")
}

fn change(delta: ModeDelta, op_post: Option<PostV2>) -> Vec<u8> {
    cbor(&DeltaWrap { delta, op_post })
}

/// Makes one thread: its settings, its contents, and its notes for the front page.
fn thread(
    t: usize,
    now: i64,
    members: &[Member],
    images: &[MediaCommitments],
    board: &Board,
) -> (Vec<u8>, Vec<u8>, Vec<Vec<u8>>) {
    let started = now - 3600 * (t as i64 * 7 + 1);
    let author = &members[t % members.len()];
    let tags = TAGS[..4].iter().skip(t % 4).take(1 + t % 3);
    let mut body = SigningBodyV2 {
        thread_id: None,
        author: [0; 32],
        author_name: None,
        timestamp: started,
        content: TEXTS[t % TEXTS.len()].into(),
        title: Some(TITLES[t % TITLES.len()].into()),
        tags: tags.map(|t| t.to_string()).collect(),
        media: t.is_multiple_of(3).then(|| images[t / 3 % images.len()]),
        post_refs: vec![],
    };
    let first = author.post(body.clone());
    let id = first.post_id();
    let mut notes = vec![
        change(
            ModeDelta::Register(author.register(&first)),
            Some(first.clone()),
        ),
        change(ModeDelta::Notice(author.note(id, &first)), None),
    ];
    let mut posts = vec![DeltaPayload::Post(first)];
    (body.thread_id, body.title, body.media) = (Some(id), None, None);
    body.tags.clear();
    for r in 0..t * 7 % 25 {
        let author = &members[(t + r + 1) % members.len()];
        body.timestamp = started + 120 * (r as i64 + 1);
        body.content = TEXTS[(t + r + 3) % TEXTS.len()].into();
        let reply = author.post(body.clone());
        notes.push(change(ModeDelta::Notice(author.note(id, &reply)), None));
        posts.push(DeltaPayload::Post(reply));
    }
    let posts = posts
        .into_iter()
        .map(|payload| DeltaEnvelope { payload }.encode());
    let params = board.thread_params(id);
    let state = apply::<ThreadShard>(&params, posts.collect()).expect("an allowed thread");
    (cbor(&params), state, notes)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [host, contracts, threads, file] = &args[..] else {
        return Err("usage: test-board <host:port> <folder of the built contracts> <number of threads> <board.json>".into());
    };
    let code = |name: &str| std::fs::read(format!("{contracts}/{name}.wasm"));
    let (index_code, thread_code) = (code("freechan_index")?, code("freechan_thread_shard")?);
    let image_code = code("freechan_media_contract")?;
    let threads: usize = threads.parse()?;
    let now = std::time::UNIX_EPOCH.elapsed()?.as_secs() as i64;

    let (admin, issuer) = (new_key(), new_key());
    let members: Vec<Member> = (0..10)
        .map(|_| {
            let key = new_key();
            let credential = admit(&issuer, &key, now);
            Member { key, credential }
        })
        .collect();
    let board = Board {
        name: "freechan".into(),
        tag: "test".into(),
        admin: public(&admin),
        issuer: certify(&admin, &issuer, now),
        index_code: ContractCode::from(&index_code[..]).hash_str(),
        thread_code: ContractCode::from(&thread_code[..]).hash_str(),
    };

    let mut node = Node::connect(host).await?;
    let mut images = Vec::new();
    for picture in PICTURES {
        let (params, state) = pack_image(picture)?;
        let image = contract(&image_code, params);
        images.push(commitments(picture, image.key()));
        put(&mut node, image, state).await?;
    }

    let mut index: Vec<Vec<u8>> = TAGS
        .iter()
        .map(|tag| {
            let tag = AddTag {
                tag: tag.to_string(),
                signature: admin.sign(&tag_body(tag, true)),
            };
            change(ModeDelta::AddTag(tag), None)
        })
        .collect();
    let make = |t| thread(t, now, &members, &images, &board);
    let workers = std::thread::available_parallelism()?.get();
    let made: Vec<_> = std::thread::scope(|scope| {
        let part = |w| scope.spawn(move || (w..threads).step_by(workers).map(make).collect());
        let parts: Vec<_> = (0..workers).map(part).collect();
        let done = parts
            .into_iter()
            .map(|p| p.join().expect("a thread could not be made"));
        done.collect::<Vec<Vec<_>>>().concat()
    });
    for (params, state, notes) in made {
        index.extend(notes);
        put(&mut node, contract(&thread_code, params), state).await?;
    }
    let params = board.index_params(None);
    let state = apply::<IndexContract>(&params, index)?;
    println!("front page: {} bytes", state.len());
    put(&mut node, contract(&index_code, cbor(&params)), state).await?;
    std::fs::write(file, serde_json::to_string(&board)?)?;
    Ok(())
}
