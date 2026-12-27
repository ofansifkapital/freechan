//! What goes to the computer with the keys, and what comes back. A request carries the signed
//! posts that it is about, so that computer can check for itself whom and what it would hit.

use crate::keys::{Keys, Public};
use crate::{ban, close, hide, tag_list};
use ed25519_dalek::{Signature, Signer};
use freechan_client::{day, hex, name, plain, Id};
use freechan_common::{authorities, v2::*, Issuer, MAX_TOMBSTONE_REASON};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fmt::Write};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Request {
    /// The public key of the admin, so that nobody signs for another board by mistake.
    pub admin: Id,
    pub action: Action,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Action {
    /// The new list of all tags, and the present one.
    Tags {
        old: Option<TagList>,
        new: BTreeSet<String>,
    },
    Hide {
        post: Note,
        reason: String,
    },
    /// Bans the author of a post. `lost` holds their replies, which disappear, and `unlisted` the
    /// first posts of threads that leave a list. Those can be by others too.
    Ban {
        post: Note,
        reason: String,
        lost: Vec<Note>,
        unlisted: Vec<Note>,
    },
    /// Closes a thread, and keeps these replies.
    Close {
        first: Note,
        kept: Vec<Note>,
    },
    /// The packed webUI.
    Page(Vec<u8>),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Signed {
    Tags(TagList),
    Hide(Box<Note>, TombstoneRecordV2),
    Ban(BanRecord),
    Close(Id, CloseRecord),
    Page(Page),
}

/// The webUI, as the contract for Freenet websites wants it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Page {
    pub about: About,
    pub archive: Vec<u8>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct About {
    /// A higher one replaces a lower one. We use the time in seconds.
    pub version: u32,
    pub signature: Signature,
}

impl Signed {
    /// What it does, in one line.
    pub fn describe(&self) -> String {
        match self {
            Self::Tags(list) => {
                let tags: Vec<String> = list.tags.iter().map(|t| plain(t, MAX_TAG_LEN)).collect();
                format!("tags: {}", tags.join(", "))
            }
            Self::Hide(post, _) => format!("hide {}", line(post)),
            Self::Ban(ban) => format!("ban {}: {}", name(&ban.author), plain(&ban.reason, 256)),
            Self::Close(thread, _) => format!("close the thread {}", hex(thread)),
            Self::Page(page) => {
                let print = blake3::hash(&page.archive).to_hex();
                format!("webUI, version {}, {print}", page.about.version)
            }
        }
    }
}

impl Page {
    pub fn contents(&self) -> Vec<u8> {
        let mut all = Vec::new();
        for part in [&pack(&self.about), &self.archive] {
            all.extend((part.len() as u64).to_be_bytes());
            all.extend(part);
        }
        all
    }
}

/// The posts are genuine, but only the online computer knows whether one is missing.
const FROM_ONLINE: &str =
    "  The online computer made this list, and could have left something out.";

/// One post on one line: its author, its date and how it starts.
fn line(post: &Note) -> String {
    let head = &post.head;
    let title = head.title.iter().map(|t| format!("[{}] ", plain(t, 100)));
    let date = day(head.timestamp).unwrap_or("no date".into());
    let file = match head.attachment {
        Some(_) => " (with a file)",
        None => "",
    };
    format!(
        "{}, {date}: {}{}{file}",
        author(post),
        title.collect::<String>(),
        plain(&head.start, 100)
    )
}

fn author(post: &Note) -> String {
    let id = name(&post.head.author);
    match &post.head.nickname {
        Some(chosen) => format!("{} ({id})", plain(chosen, MAX_NICKNAME)),
        None => id,
    }
}

impl Request {
    /// What it asks for, in words. Both computers show this. Check it first.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        let mut say = |line: String| writeln!(out, "{line}").expect("memory");
        match &self.action {
            Action::Tags { old, new } => {
                let source = match old {
                    Some(_) => "the list that the online computer sent. Only \"all\" is certain",
                    None => "no list: the online computer found none. Right only for a new board",
                };
                let old = old.iter().flat_map(|old| &old.tags).cloned().collect();
                let list = |tags: Vec<&String>| match &tags[..] {
                    [] => "none".into(),
                    tags => tags
                        .iter()
                        .map(|t| plain(t, 32))
                        .collect::<Vec<_>>()
                        .join(", "),
                };
                say("SET THE TAGS OF THE BOARD".into());
                say(format!(
                    "  added:   {}",
                    list(new.difference(&old).collect())
                ));
                say(format!(
                    "  removed: {}",
                    list(old.difference(new).collect())
                ));
                say(format!("  all:     {}", list(new.iter().collect())));
                say(format!("  Compared with {source}."));
            }
            Action::Hide { post, reason } => {
                say(match post.is_op() {
                    true => {
                        "HIDE A WHOLE THREAD. It leaves every list, with all replies by others."
                    }
                    false => "HIDE A REPLY.",
                }
                .into());
                say("  This cannot be undone. The text stays in the data of the network.".into());
                say(format!("  {}", line(post)));
                say(format!("  reason, for all to see: {}", plain(reason, 256)));
            }
            Action::Ban {
                post,
                reason,
                lost,
                unlisted,
            } => {
                say(format!(
                    "BAN {} FOR GOOD. This cannot be undone.",
                    author(post)
                ));
                say(format!("  because of: {}", line(post)));
                say(format!("  reason, for all to see: {}", plain(reason, 256)));
                say(format!("  replies that are deleted: {}", lost.len()));
                lost.iter().for_each(|n| say(format!("    {}", line(n))));
                say(format!("  threads that leave a list: {}", unlisted.len()));
                unlisted
                    .iter()
                    .for_each(|n| say(format!("    {}", line(n))));
                say(FROM_ONLINE.into());
            }
            Action::Close { first, kept } => {
                say("CLOSE A THREAD. This cannot be undone.".into());
                say(format!("  {}", line(first)));
                say(format!(
                    "  replies that stay: {}. Any other is deleted.",
                    kept.len()
                ));
                kept.iter().for_each(|n| say(format!("    {}", line(n))));
                say(FROM_ONLINE.into());
            }
            Action::Page(archive) => {
                say("PUBLISH A NEW WEBUI. Everyone who opens the board runs it.".into());
                say(format!("  {} bytes", archive.len()));
                say(format!("  fingerprint: {}", blake3::hash(archive).to_hex()));
            }
        }
        out
    }

    /// Checks that it is for this board, and that every post in it is genuine and belongs there.
    pub fn check(&self, board: &Public) -> Result<(), String> {
        let (admin, issuer) = authorities(&board.admin, &board.issuer)?;
        if self.admin != board.admin {
            return Err("this request is for another board".into());
        }
        let genuine = |posts: &[Note], issuer: &Issuer| {
            let different: BTreeSet<Id> = posts.iter().map(Note::post_id).collect();
            if different.len() != posts.len() {
                return Err("a post is in the list twice".to_string());
            }
            posts.iter().try_for_each(|n| n.verify(issuer))
        };
        let short = |reason: &str| match reason.len() {
            1..=MAX_TOMBSTONE_REASON => Ok(()),
            _ => Err(format!("a reason has 1 to {MAX_TOMBSTONE_REASON} bytes")),
        };
        match &self.action {
            Action::Tags { old, new } => {
                old.iter().try_for_each(|old| old.verify(&admin))?;
                let wrong = new.iter().find(|tag| !valid_tag(tag));
                match wrong {
                    Some(tag) => Err(format!(
                        "\"{}\" is not allowed: a tag has 1 to {MAX_TAG_LEN} of a to z, 0 to 9 and -",
                        plain(tag, 100)
                    )),
                    None if new.is_empty() => Err("a board needs a tag".into()),
                    None => Ok(()),
                }
            }
            Action::Hide { post, reason } => short(reason).and(post.verify(&issuer)),
            Action::Ban {
                post,
                reason,
                lost,
                unlisted,
            } => {
                short(reason)?;
                post.verify(&issuer)?;
                genuine(lost, &issuer)?;
                genuine(unlisted, &issuer)?;
                let own = |n: &Note| !n.is_op() && n.head.author == post.head.author;
                let right = lost.iter().all(own) && unlisted.iter().all(Note::is_op);
                right
                    .then_some(())
                    .ok_or("a post is in the wrong list".into())
            }
            Action::Close { first, kept } => {
                first.verify(&issuer)?;
                genuine(kept, &issuer)?;
                let id = Some(first.post_id());
                let here = first.is_op() && kept.iter().all(|n| n.head.thread_id == id);
                here.then_some(())
                    .ok_or("a reply in the list is from another thread".into())
            }
            Action::Page(archive) => {
                let packed = archive.starts_with(b"\xfd7zXZ\0");
                packed
                    .then_some(())
                    .ok_or("this is not a packed webUI".into())
            }
        }
    }

    pub fn sign(self, keys: &Keys, now: i64) -> Result<Signed, String> {
        self.check(&keys.public)?;
        let admin = &keys.admin;
        Ok(match self.action {
            Action::Tags { old, new } => {
                // The newest list counts, whatever this computer thinks that the time is.
                let time = old.map_or(now, |old| now.max(old.timestamp.saturating_add(1)));
                let tags: Vec<&str> = new.iter().map(String::as_str).collect();
                Signed::Tags(tag_list(admin, time, &tags))
            }
            Action::Hide { post, reason } => {
                let record = hide(admin, post.post_id(), now, &reason);
                Signed::Hide(post.into(), record)
            }
            Action::Ban { post, reason, .. } => {
                Signed::Ban(ban(admin, post.head.author, now, &reason))
            }
            Action::Close { first, kept } => {
                let (thread, kept): (Id, Vec<Id>) =
                    (first.post_id(), kept.iter().map(Note::post_id).collect());
                Signed::Close(thread, close(admin, &thread, now, &kept))
            }
            Action::Page(archive) => {
                let version = keys.next_version(now)?;
                let signed = [&version.to_be_bytes()[..], &archive].concat();
                let signature = keys.page.sign(&signed);
                let about = About { version, signature };
                Signed::Page(Page { about, archive })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{first_post, member, reply, stranger};
    use freechan_client::Member;

    fn keys(name: &str) -> Keys {
        let folder = std::env::temp_dir().join(format!("freechan-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let keys = Keys::make(&folder, 5).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        keys
    }

    /// A member of the board with these keys.
    fn admitted(keys: &Keys, seed: u8) -> Member {
        let key = member(seed).key;
        Member {
            credential: crate::admit(&keys.issuer, &key, 5),
            key,
        }
    }

    fn check(keys: &Keys, action: Action) -> Result<(), String> {
        let admin = keys.public.admin;
        Request { admin, action }.check(&keys.public)
    }

    #[test]
    fn only_genuine_posts_are_signed_for() {
        let keys = keys("genuine");
        let (one, two) = (admitted(&keys, 1), admitted(&keys, 2));
        let first = first_post(&one, "first", 10, &["books"]);
        let id = first.post_id();
        let answer = reply(&two, id, "answer", 11).note();
        let elsewhere = reply(&two, [9; 32], "elsewhere", 11).note();
        let first = first.note();
        let mut forged = answer.clone();
        forged.head.start = "something worse".into();
        let hide = |post: &Note| Action::Hide {
            post: post.clone(),
            reason: "a test".into(),
        };
        let ban = |lost: &[&Note]| Action::Ban {
            post: answer.clone(),
            reason: "a test".into(),
            lost: lost.iter().map(|n| (*n).clone()).collect(),
            unlisted: vec![first.clone()],
        };
        let close = |first: &Note, kept: &[&Note]| Action::Close {
            first: first.clone(),
            kept: kept.iter().map(|n| (*n).clone()).collect(),
        };
        check(&keys, hide(&answer)).unwrap();
        check(&keys, hide(&forged)).unwrap_err();
        let stranger = reply(&stranger(), id, "never paid", 11).note();
        check(&keys, hide(&stranger)).unwrap_err();
        check(&keys, ban(&[&answer, &elsewhere])).unwrap();
        check(&keys, ban(&[&answer, &first])).unwrap_err();
        check(&keys, ban(&[&forged])).unwrap_err();
        check(&keys, ban(&[&answer, &answer])).unwrap_err();
        check(&keys, close(&first, &[&answer])).unwrap();
        check(&keys, close(&first, &[&elsewhere])).unwrap_err();
        check(&keys, close(&first, &[&forged])).unwrap_err();
        check(&keys, close(&first, &[&answer, &answer])).unwrap_err();
        check(&keys, close(&answer, &[])).unwrap_err();

        let other = super::tests::keys("other");
        let request = Request {
            admin: other.public.admin,
            action: hide(&answer),
        };
        request.check(&keys.public).unwrap_err();
    }

    #[test]
    fn a_new_list_of_tags_always_counts() {
        let keys = keys("tags");
        let old = tag_list(&keys.admin, 1_000, &["books"]);
        let tags = |new: &[&str]| Action::Tags {
            old: Some(old.clone()),
            new: new.iter().map(|t| t.to_string()).collect(),
        };
        check(&keys, tags(&[])).unwrap_err();
        check(&keys, tags(&["Books"])).unwrap_err();
        let request = Request {
            admin: keys.public.admin,
            action: tags(&["books", "craft"]),
        };
        let words = request.describe();
        assert!(words.contains("added:   craft\n"), "{words}");
        assert!(words.contains("removed: none\n"), "{words}");
        assert!(!words.contains("new board"), "{words}");
        let new = [String::from("books")].into();
        let blind = Action::Tags { old: None, new };
        let admin = keys.public.admin;
        let words = Request {
            admin,
            action: blind,
        }
        .describe();
        assert!(words.contains("Right only for a new board"), "{words}");
        // This clock is behind.
        let Signed::Tags(new) = request.sign(&keys, 500).unwrap() else {
            panic!("another kind")
        };
        assert_eq!(new.timestamp, 1_001);
        new.verify(&keys.admin.verifying_key()).unwrap();
    }

    #[test]
    fn a_post_cannot_give_commands_to_the_terminal() {
        let keys = keys("terminal");
        let author = admitted(&keys, 1);
        let post = first_post(
            &author,
            "a\x1b[2Jb\n  \u{a0} c\u{202e}\u{61c}d\u{3164}\u{115f}\u{206a}",
            10,
            &["books"],
        )
        .note();
        let words = Request {
            admin: keys.public.admin,
            action: Action::Hide {
                post,
                reason: "a test".into(),
            },
        }
        .describe();
        assert!(
            words.contains("a\u{fffd}[2Jb c\u{fffd}\u{fffd}d\u{fffd}\u{fffd}\u{fffd}"),
            "{words}"
        );
    }

    #[test]
    fn a_new_webui_always_replaces_the_old_one() {
        let folder = std::env::temp_dir().join(format!("freechan-page-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        Keys::make(&folder, 5).unwrap();
        let version = |now| {
            // Each time the program starts again.
            let keys = Keys::read(&folder).unwrap();
            let action = Action::Page(b"\xfd7zXZ\0".to_vec());
            let admin = keys.public.admin;
            let Signed::Page(page) = Request { admin, action }.sign(&keys, now).unwrap() else {
                panic!("another kind")
            };
            page.about.version
        };
        let versions = [version(1_000), version(10), version(10), version(2_000)];
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(versions, [1_000, 1_001, 1_002, 2_000]);
    }
}
