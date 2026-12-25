//! What every client does in the same way: find the boxes of a board, read them, and work
//! out what to show.

mod board;
mod node;
mod page;

pub use board::{cbor, Board, Id};
pub use node::Node;
pub use page::{ago, front_page, posts, FrontPage, Line, Row};
