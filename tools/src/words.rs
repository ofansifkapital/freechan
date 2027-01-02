//! What the admin reads before saying yes. Posts can hold anything, so nothing from them goes to
//! the terminal as it is.

use freechan_client::{day, name, plain, public_text, Board};
use freechan_common::{v2::*, Id};
use freenet_stdlib::prelude::ContractInstanceId;
use std::collections::BTreeSet;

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

fn lines(posts: &[Note]) -> String {
    posts.iter().map(|n| format!("    {}\n", line(n))).collect()
}

fn reason(why: &str) -> String {
    format!("  reason, for all to see: {}\n", plain(why, MAX_REASON))
}

/// `found` is the list that Freenet has, and `known` says whether there was any to start from.
pub fn tags(found: Option<&TagList>, known: bool, new: &BTreeSet<String>) -> String {
    let old: BTreeSet<String> = found.iter().flat_map(|l| &l.tags).cloned().collect();
    let line = |what, tags: Vec<&String>| {
        let tags: Vec<String> = tags.iter().map(|t| plain(t, MAX_TAG_LEN)).collect();
        format!("  {what:8} {}\n", tags.join(", "))
    };
    let added: Vec<_> = new.difference(&old).collect();
    let removed: Vec<_> = old.difference(new).collect();
    let mut words = match (&added[..], &removed[..]) {
        (_, []) => "ADD TAGS TO THE BOARD\n",
        ([], _) => "REMOVE A TAG FROM THE BOARD\n",
        _ => "CHANGE THE TAGS OF THE BOARD\n",
    }
    .to_string();
    if !added.is_empty() {
        words += &line("new:", added);
    }
    let removes = !removed.is_empty();
    if removes {
        words += &line("removed:", removed);
    }
    words += &line("all:", new.iter().collect());
    if removes {
        words += "  Its threads stay on the front page, but no longer show this tag.\n  \
            Its page gets no new posts. If you add the tag again later, those posts are missing there.\n";
    }
    if !known {
        words += "  No earlier list was found, on Freenet or on this computer. That is right only for a \
            new board.\n";
    }
    words
}

pub fn hide(post: &Note, why: &str) -> String {
    let what = match post.is_op() {
        true => "HIDE A WHOLE THREAD. It leaves every list, with all replies by others.",
        false => "HIDE A REPLY.",
    };
    format!(
        "{what}\n  This cannot be undone. The text stays in the data of the network.\n  {}\n{}",
        line(post),
        reason(why)
    )
}

/// `lost` holds the replies that disappear, and `unlisted` the first posts of threads that leave a
/// list. Those can be by others too.
fn loss(lost: &[Note], unlisted: &[Note]) -> String {
    format!(
        "  replies that are deleted: {}\n{}  threads that leave a list: {}\n{}",
        lost.len(),
        lines(lost),
        unlisted.len(),
        lines(unlisted)
    )
}

pub fn ban(post: &Note, why: &str, lost: &[Note], unlisted: &[Note]) -> String {
    format!(
        "BAN {} FOR GOOD. This cannot be undone.\n  because of: {}\n{}{}",
        author(post),
        line(post),
        reason(why),
        loss(lost, unlisted)
    )
}

/// `admitted` holds those whom this computer admitted with the key, if it has a list of them.
pub fn ban_issuer(
    record: &BanRecord,
    admitted: Option<&BTreeSet<Id>>,
    lost: &[Note],
    unlisted: &[Note],
) -> String {
    let forgotten = admitted.map(|all| all.difference(&record.keep).count());
    let warning = match forgotten {
        Some(0) => String::new(),
        None => "  WARNING: this computer has no list for this issuer, so it cannot check yours.\n"
            .into(),
        Some(n) => format!(
            "  WARNING: {n} members whom you admitted with this key are not in your list.\n"
        ),
    };
    format!(
        "BAN AN ISSUER FOR GOOD, with everyone they admitted, except {} members in your list.\n  \
         {}{warning}{}{}",
        record.keep.len(),
        public_text(&record.key, ""),
        reason(&record.reason),
        loss(lost, unlisted)
    )
}

pub fn close(first: &Note, kept: &[Note]) -> String {
    format!(
        "CLOSE A THREAD. This cannot be undone.\n  {}\n  replies that stay: {}. Any other is deleted.\n{}",
        line(first),
        kept.len(),
        lines(kept)
    )
}

pub fn page(address: &ContractInstanceId, archive: &[u8]) -> String {
    format!(
        "PUBLISH A NEW WEBUI. Everyone who opens the board runs it.\n  address: {address}\n  \
         {} bytes, fingerprint: {}\n",
        archive.len(),
        blake3::hash(archive).to_hex()
    )
}

pub fn moved(board: &Board) -> String {
    let same = |old: &Option<String>, new| if old == new { "stays" } else { "new" };
    let old = &board.earlier[0];
    let new = &board.contracts;
    format!(
        "MOVE THE BOARD TO NEW CONTRACTS. Members carry the posts when they open a page.\n  \
         lists:      {}\n  threads:    {}\n  reputation: {}\n  profiles:   {}\n  Do this only for contracts that were \
         tested with the posts of the old ones.\n",
        same(&Some(old.index.clone()), &Some(new.index.clone())),
        same(&Some(old.thread.clone()), &Some(new.thread.clone())),
        same(&old.reputation, &new.reputation),
        same(&old.profile, &new.profile),
    )
}

pub fn approve(issuer: &Id) -> String {
    format!(
        "LET AN ISSUER ADMIT MEMBERS. Whoever has this key can make any number of them.\n  {}",
        public_text(issuer, "")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ban_issuer as signed_ban, public, tag_list, testing::*};

    #[test]
    fn the_list_of_tags_shows_what_changes() {
        let old = tag_list(&admin(), 1, &["books", "old"]);
        let words = |found, known, new: &[&str]| {
            tags(found, known, &new.iter().map(|t| t.to_string()).collect())
        };
        assert_eq!(
            words(Some(&old), true, &["books", "craft", "old"]),
            "ADD TAGS TO THE BOARD\n  new:     craft\n  all:     books, craft, old\n"
        );
        let removed = words(Some(&old), true, &["books"]);
        let start = "REMOVE A TAG FROM THE BOARD\n  removed: old\n  all:     books\n  Its threads";
        assert!(removed.starts_with(start), "{removed}");
        // What was signed before never arrived.
        let both = words(Some(&old), true, &["craft", "old"]);
        assert!(
            both.contains("new:     craft\n  removed: books\n"),
            "{both}"
        );
        assert!(!both.contains("No earlier list"), "{both}");
        assert!(words(None, false, &["books"]).contains("No earlier list was found"));
    }

    #[test]
    fn a_ban_of_an_issuer_says_when_the_list_may_be_wrong() {
        let [one, two] = [1, 2].map(|seed| member(seed).id());
        let ban = signed_ban(&admin(), public(&issuer()), &[one], 1, "");
        let words = |admitted: Option<BTreeSet<Id>>| ban_issuer(&ban, admitted.as_ref(), &[], &[]);
        assert!(!words(Some([one].into())).contains("WARNING"));
        assert!(words(Some([one, two].into())).contains("WARNING: 1 members"));
        assert!(words(None).contains("WARNING: this computer has no list"));
    }

    #[test]
    fn a_post_cannot_give_commands_to_the_terminal() {
        let text = "a\x1b[2Jb\n  \u{a0} c\u{202e}\u{61c}d\u{3164}\u{115f}\u{206a}";
        let post = first_post(&member(1), text, 10, &["books"]).note();
        let clean = "a\u{fffd}[2Jb c\u{fffd}\u{fffd}d\u{fffd}\u{fffd}\u{fffd}";
        let posts = [post.clone()];
        for words in [
            hide(&post, text),
            ban(&post, text, &posts, &posts),
            close(&post, &posts),
        ] {
            assert!(words.contains(clean), "{words}");
            assert!(
                !words.contains('\x1b') && !words.contains('\u{202e}'),
                "{words}"
            );
        }
    }
}
