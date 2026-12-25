//! What every client does in the same way: find the boxes of a board, read them, and work
//! out what to show.

mod board;
mod front;
mod node;
mod route;
mod text;
mod thread;

pub use board::{cbor, Board, Id};
pub use front::{ago, front_page, posts, FrontPage, Line, Row};
pub use node::{read, Node};
pub use route::{hex, short, Route};
pub use text::{read_text, Piece, TextLine};
pub use thread::{thread_page, Body, Post, ThreadPage};
