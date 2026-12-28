//! Writing a post, and sending it to every box that it belongs in. Sending the same post again
//! changes nothing, so after a failure a client can simply start over.

use crate::{
    bans, deliver, gather, open, pack_file, quoted, Board, Id, List, Member, Month, Node,
    ProfileBox, ThreadBox,
};
use freechan_common::v2::*;
use freechan_index::IndexState;
use freechan_thread_shard::{ThreadShardState, MAX_POSTS, MAX_REPLIES_PER_AUTHOR};
use freechan_user_shard::UserShardState;

/// What a member writes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub nickname: String,
    /// Only for a new thread, as are the tags.
    pub title: String,
    pub tags: Vec<String>,
    pub text: String,
    pub attachment: Option<Attachment>,
}

impl Draft {
    /// Signs it as a reply in this thread, or as a new one. `known` holds the posts that `>>`
    /// can mean. The errors are for the member to read.
    pub fn sign(
        &self,
        by: &Member,
        thread_id: Option<Id>,
        known: &[PostRef],
        now: i64,
    ) -> Result<PostV2, String> {
        let first = thread_id.is_none();
        let (nickname, title) = (self.nickname.trim(), self.title.trim());
        let post_refs = quoted(&self.text, known);
        let problem = if !nickname.is_empty() && !valid_nickname(nickname) {
            format!("A name has at most {MAX_NICKNAME} characters: only a to z and _.")
        } else if first && title.is_empty() {
            "A thread needs a title.".into()
        } else if first && title.len() > MAX_TITLE_V2 {
            "The title is too long.".into()
        } else if first && self.tags.is_empty() {
            "Choose at least one tag.".into()
        } else if self.tags.len() > MAX_TAGS_V2 {
            format!("Choose at most {MAX_TAGS_V2} tags.")
        } else if self.text.trim().is_empty() {
            "Write something first.".into()
        } else if self.text.len() > MAX_POST_TEXT {
            format!(
                "The text has {} bytes. The limit is {MAX_POST_TEXT}.",
                self.text.len()
            )
        } else if post_refs.len() > MAX_POST_REFS {
            format!("A post can quote at most {MAX_POST_REFS} others.")
        } else {
            return Ok(by.write(SigningBodyV2 {
                thread_id,
                issuer: by.issuer,
                author: by.id(),
                nickname: (!nickname.is_empty()).then(|| nickname.into()),
                timestamp: now,
                content: self.text.clone(),
                title: first.then(|| title.into()),
                tags: if first { self.tags.clone() } else { vec![] },
                attachment: self.attachment.clone(),
                post_refs,
            }));
        };
        Err(problem)
    }
}

/// Puts a file on Freenet, and returns what a post says about it.
pub async fn send_file(node: &mut Node, file: &[u8], name: &str) -> Result<File, String> {
    let (new, contents, file) = pack_file(file, name)?;
    node.put(new, contents).await?;
    Ok(file)
}

/// Sends a signed post. `code` gives the built contract with this name, for a box that does not
/// exist yet. When this returns an error, the post may be in its thread already, but not on every
/// page that should list it.
pub async fn send(
    node: &mut Node,
    board: &Board,
    code: impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    post: &PostV2,
) -> Result<(), String> {
    let (issuer, author) = (&post.body.issuer, &post.body.author);
    let (bans, tags) = bans_and_tags(node, board, &code, issuer, author).await?;
    // Without them, the post would miss its tag pages.
    let tags = tags.ok_or("The tags of the board have not arrived yet. Try again.")?;
    let mut to = Sender {
        node,
        code,
        board,
        bans,
        tags: tags.tags.into_iter().collect(),
    };
    let (note, id) = (post.note(), post.post_id());
    let thread_id = note.thread_id();
    let thread = ThreadBox(thread_id);
    let missing = "Freenet cannot find this thread.";

    // Not to a thread that is not there: the reply would make a box with nothing to reply to.
    if !post.is_op() {
        let held = open(to.node, board, &to.code, &thread).await?;
        held.and_then(|held| held.op).ok_or(missing)?;
    }
    let mut new = ThreadShardState {
        moderation: to.bans.clone(),
        ..Default::default()
    };
    match post.is_op() {
        true => new.op = Some(post.clone()),
        false => drop(new.replies.insert(id, post.clone())),
    }
    deliver(to.node, board, &to.code, &thread, &new).await?;

    // A box says nothing when it leaves a post out.
    let held: Option<ThreadShardState> = to.node.read(board.thread(thread_id).id()).await?;
    let held = held.ok_or(missing)?;
    if let Some(why) = left_out(&held, post) {
        return Err(why);
    }
    let first = held.op.as_ref().ok_or(missing)?.note();
    let listed = to.list(post, first).await;
    listed.map_err(|why| {
        format!("Your post is in the thread, but not on every page yet. Try again. ({why})")
    })
}

/// Those of the front page. An error if this member is banned.
pub(crate) async fn bans_and_tags(
    node: &mut Node,
    board: &Board,
    code: &impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    issuer: &Id,
    member: &Id,
) -> Result<(Moderation, Option<TagList>), String> {
    let front = open(node, board, code, &List::Front).await?;
    let front = front.ok_or("Freenet cannot find the front page of this board. Try again.")?;
    if front.moderation.is_banned(issuer, member) {
        return Err(BANNED.into());
    }
    // No box knows of the others, so clients carry the bans to each that they write to.
    let bans = Moderation {
        bans: front.moderation.bans,
        ..Default::default()
    };
    Ok((bans, front.tags))
}

struct Sender<'a, C> {
    node: &'a mut Node,
    code: C,
    board: &'a Board,
    bans: Moderation,
    /// Those of the board.
    tags: Vec<String>,
}

impl<C: AsyncFn(&'static str) -> Result<Vec<u8>, String>> Sender<'_, C> {
    /// Puts a post that is in its thread on every page that should list it. `first` is the
    /// first post of the thread.
    async fn list(&mut self, post: &PostV2, first: Note) -> Result<(), String> {
        let (note, board) = (post.note(), self.board);

        // Together, or a page that has forgotten the thread would forget the reply too.
        let both = IndexState {
            notes: [&first, &note].map(|n| (n.post_id(), n.clone())).into(),
            moderation: self.bans.clone(),
            ..Default::default()
        };
        for list in lists_with(&first, &self.tags) {
            deliver(self.node, board, &self.code, &list, &both).await?;
        }

        let author = note.head.author;
        let profile = UserShardState {
            notes: [(note.post_id(), note.clone())].into(),
            moderation: self.bans.clone(),
        };
        deliver(self.node, board, &self.code, &ProfileBox(author), &profile).await?;

        let mut others: Vec<Id> = note.head.post_refs.iter().map(|r| r.thread_id).collect();
        others.sort();
        others.dedup();
        for other in others
            .into_iter()
            .filter(|other| *other != note.thread_id())
        {
            let quote = ThreadShardState {
                quotes: [(note.post_id(), note.clone())].into(),
                moderation: self.bans.clone(),
                ..Default::default()
            };
            // The other thread may be gone, and this post does not need it.
            let (address, quote) = (board.thread(other), pack(&quote));
            let sent = self.node.update(address, quote.clone()).await;
            // Or nobody has opened it since a move.
            if sent.is_err() && !board.earlier.is_empty() {
                let _ = open(self.node, board, &self.code, &ThreadBox(other)).await;
                let _ = self.node.update(address, quote).await;
            }
        }
        Ok(())
    }
}

/// The lists that hold the notes of a thread. `tags` are those of the board.
pub fn lists_with(first: &Note, tags: &[String]) -> Vec<List> {
    let mut lists = vec![List::Front];
    let known = first.head.tags.iter().filter(|tag| tags.contains(tag));
    lists.extend(known.cloned().map(List::Tag));
    // Replies too: they can keep the thread there when its author is banned.
    lists.extend(Month::of(first.head.timestamp).map(List::Archive));
    lists
}

const BANNED: &str = "This key is banned.";

/// Why a thread did not take a post. `None` if it did.
pub fn left_out(thread: &ThreadShardState, post: &PostV2) -> Option<String> {
    let author = &post.body.author;
    let by_author = |p: &&PostV2| p.body.author == *author;
    let held = match post.is_op() {
        true => thread.op.is_some(),
        false => thread.replies.contains_key(&post.post_id()),
    };
    if held {
        return None;
    }
    Some(if thread.moderation.is_banned(&post.body.issuer, author) {
        BANNED.into()
    } else if thread.closed.is_some() {
        "This thread is closed.".into()
    } else if thread.replies.values().filter(by_author).count() >= MAX_REPLIES_PER_AUTHOR {
        format!("You have {MAX_REPLIES_PER_AUTHOR} replies in this thread, which is the limit.")
    } else if thread.replies.len() >= MAX_POSTS - 1 {
        format!("This thread is full: it has {MAX_POSTS} posts.")
    } else {
        "The thread did not take the post. Try again.".into()
    })
}

/// The name that a member chose for their last post. `code` is as in `send`.
pub async fn nickname(
    node: &mut Node,
    board: &Board,
    code: impl AsyncFn(&'static str) -> Result<Vec<u8>, String>,
    member: Id,
) -> Result<Option<String>, String> {
    // Not only the newest box: a hidden post, a reply or a stranger may have made it before this.
    let bans = match board.earlier.is_empty() {
        true => Moderation::default(),
        false => bans(node, board).await?,
    };
    let place = ProfileBox(member);
    let boxes = gather(node, board, [place]).await?.remove(0);
    let (profile, missing) = boxes.whole(board, &bans).unzip();
    if let Some(missing) = missing.flatten() {
        // If this fails, the next login does it.
        let _ = deliver(node, board, &code, &place, &missing).await;
    }
    let notes = profile.iter().flat_map(|p| p.notes.values());
    let last = notes.max_by_key(|n| n.head.timestamp);
    Ok(last.and_then(|n| n.head.nickname.clone()))
}
