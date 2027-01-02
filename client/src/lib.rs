//! What every client does in the same way: find the boxes of a board, read them, and work
//! out what to show.

mod board;
mod delegate;
mod file;
mod keep;
mod list;
mod member;
mod moved;
mod name;
mod node;
mod profile;
mod route;
mod send;
mod text;
mod thread;
mod vote;

pub use board::{Board, Contracts, Id};
pub use delegate::{KeyHolder, LoggedIn};
pub use file::{
    contract, fits, is_preview, kind, link, pack_file, path, Kind, MAX_BOX, MAX_FILE, MAX_PREVIEW,
    MAX_PREVIEW_SIDE,
};
pub use keep::{Chosen, Keeper, Progress};
pub use list::{
    ago, best_and_newest, day, known, listing, posts, Author, Line, List, Listing, Row,
};
pub use member::{
    certificate_text, new_key, public, public_text, secret_text, Member, Pass, Signer,
};
pub use moved::{
    carry, deliver, gather, open, Gathered, Place, ProfileBox, ReputationBox, ThreadBox,
};
pub use name::name;
pub use node::{read, Node};
pub use profile::{profile, Answers, Profile};
pub use route::{from_hex, hex, long, short, Route};
pub use send::{left_out, lists_with, nickname, send, send_file, Draft};
pub use text::{plain, quote, quoted, read_text, Piece, TextLine};
pub use thread::{thread_page, Body, Post, ThreadPage};
pub use vote::{judge, scores, vote, weights, Score, Tally, Weights};
