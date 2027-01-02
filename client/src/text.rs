//! The text of a post, taken apart into what a page shows. Only addresses that start with
//! `http://` or `https://` become links, so a link can never run a program.

use crate::route::{long, short, starts_with};
use crate::Id;
use freechan_common::v2::{Head, PostRef};
use std::ops::RangeInclusive;

#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    /// Starts with `>`, but not with `>>`.
    pub quote: bool,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String),
    Web(String),
    /// `>>1a2b3c4d`, and the post it means.
    Post(String, PostRef),
}

/// `known` holds the posts that `>>` can mean. The first one that fits is taken.
pub fn read_text(text: &str, known: &[PostRef]) -> Vec<TextLine> {
    text.lines().map(|line| read_line(line, known)).collect()
}

/// The posts that a text quotes, each once.
pub fn quoted(text: &str, known: &[PostRef]) -> Vec<PostRef> {
    let mut quoted = Vec::new();
    for piece in read_text(text, known).into_iter().flat_map(|l| l.pieces) {
        match piece {
            Piece::Post(_, post) if !quoted.contains(&post) => quoted.push(post),
            _ => {}
        }
    }
    quoted
}

/// The start of a post for a list, with the numbers that it quotes as short as on its own page.
pub(crate) fn start(head: &Head) -> String {
    with_numbers(&head.start, &head.post_refs, short)
}

/// A line of a post as a quote in a reply. `known` holds the posts that it names.
pub fn quote(line: &str, known: &[PostRef]) -> String {
    // A form would begin a new line there, and the rest would look like the words of whoever replies.
    let line = line.replace('\r', " ");
    format!("> {}\n", with_numbers(&line, known, long))
}

fn with_numbers(text: &str, known: &[PostRef], number: fn(&Id) -> String) -> String {
    let show = |piece| match piece {
        Piece::Text(text) | Piece::Web(text) => text,
        Piece::Post(_, post) => format!(">>{}", number(&post.post_id)),
    };
    let lines: Vec<String> = read_text(text, known)
        .into_iter()
        .map(|line| line.pieces.into_iter().map(show).collect())
        .collect();
    lines.join("\n")
}

/// The start of a text, on one line and safe to print. Without this, a post could give commands to
/// a terminal, show its letters in another order, or push a line of its own under the first.
pub fn plain(text: &str, length: usize) -> String {
    let odd =
        |c: char| c.is_control() || TURNS.contains(c) || UNSEEN.iter().any(|u| u.contains(&c));
    let words: Vec<&str> = text.split_whitespace().collect();
    let start = words.join(" ").chars().take(length).collect::<String>();
    start.replace(odd, "\u{fffd}")
}

fn read_line(line: &str, known: &[PostRef]) -> TextLine {
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut rest = line;
    while let Some(next) = rest.chars().next() {
        let found = web(rest).or_else(|| post(rest, known));
        let length = match found {
            Some((piece, length)) => {
                if !plain.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut plain)));
                }
                pieces.push(piece);
                length
            }
            None => {
                plain.push(next);
                next.len_utf8()
            }
        };
        rest = &rest[length..];
    }
    if !plain.is_empty() {
        pieces.push(Piece::Text(plain));
    }
    TextLine {
        quote: line.starts_with('>') && !line.starts_with(">>"),
        pieces,
    }
}

/// Turns around the text after it.
const TURNS: &str = "\u{61c}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}";
/// Takes up no room, or looks like a space: what Unicode calls "default ignorable", the marks for
/// notes between lines, and the empty letter of Braille.
const UNSEEN: [RangeInclusive<char>; 16] = [
    '\u{ad}'..='\u{ad}',
    '\u{34f}'..='\u{34f}',
    '\u{115f}'..='\u{1160}',
    '\u{17b4}'..='\u{17b5}',
    '\u{180b}'..='\u{180f}',
    '\u{200b}'..='\u{200d}',
    '\u{2060}'..='\u{206f}',
    '\u{2800}'..='\u{2800}',
    '\u{3164}'..='\u{3164}',
    '\u{fe00}'..='\u{fe0f}',
    '\u{feff}'..='\u{feff}',
    '\u{ffa0}'..='\u{ffa0}',
    '\u{fff0}'..='\u{fffb}',
    '\u{1bca0}'..='\u{1bca3}',
    '\u{1d173}'..='\u{1d17a}',
    '\u{e0000}'..='\u{e0fff}',
];

/// An address at the start of the text, without the punctuation of the sentence around it.
fn web(text: &str) -> Option<(Piece, usize)> {
    let scheme = ["https://", "http://"]
        .into_iter()
        .find(|s| text.starts_with(s))?;
    let end = text.find(|c: char| {
        c.is_whitespace() || c.is_control() || "<>\"".contains(c) || TURNS.contains(c)
    });
    let mut address = &text[..end.unwrap_or(text.len())];
    let count = |c| address.matches(c).count();
    let (opened, mut closed) = (count('('), count(')'));
    while let Some(last) = address.chars().last() {
        match last {
            ')' if closed > opened => closed -= 1,
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' => {}
            _ => break,
        }
        address = &address[..address.len() - last.len_utf8()];
    }
    (address.len() > scheme.len()).then(|| (Piece::Web(address.into()), address.len()))
}

fn post(text: &str, known: &[PostRef]) -> Option<(Piece, usize)> {
    let id = text.strip_prefix(">>")?;
    let end = id.find(|c: char| !c.is_ascii_hexdigit());
    let id = &id[..end.unwrap_or(id.len())];
    if id.len() < 8 {
        return None;
    }
    let meant = known.iter().find(|p| starts_with(&p.post_id, id))?;
    let shown = &text[..2 + id.len()];
    Some((Piece::Post(shown.into(), *meant), shown.len()))
}
