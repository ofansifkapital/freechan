//! The records that make up a board, and how a box keeps them.

mod admin;
mod contents;
mod envelope;
mod keep;
mod post;
mod vote;

pub use admin::{BanRecord, CloseRecord, TagList, TombstoneRecordV2, MAX_REASON};
pub use contents::{difference, filed, is_valid, summary, updated, Contents, Moderation};
pub use envelope::{DeltaEnvelope, DeltaPayload, ENVELOPE_VERSION};
pub use keep::{keep, keep_first, pack, replace, replaces, retain, retain_one, Wanted};
pub use post::{
    valid_file_name, valid_nickname, valid_tag, Attachment, File, Head, Note, PostRef, PostV2,
    SigningBodyV2, MAX_FILE_NAME, MAX_NICKNAME, MAX_POST_REFS, MAX_POST_TEXT, MAX_TAGS_V2,
    MAX_TAG_LEN, MAX_TITLE_V2, POST_NAMESPACE,
};
pub use vote::{Ballot, Ballots, Line, Opinion, MAX_BALLOTS, MAX_LINES};
