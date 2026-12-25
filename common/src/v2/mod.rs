//! The records that make up a board.

mod admin;
mod envelope;
mod keep;
mod notices;
mod post;
mod vote;

pub use admin::{BanRecord, CloseRecord, TombstoneNotice, TombstoneRecordV2};
pub use envelope::{DeltaEnvelope, DeltaPayload, QuoteAttestation, ENVELOPE_VERSION};
pub use keep::{digest, keep, pack, replaces};
pub use notices::{NoticeAction, PostNotice, RegisterThread, REGISTER_THREAD_DOMAIN};
pub use post::{
    post_id_from_signing_bytes, thread_id_from_op, MediaCommitments, PostRef, PostV2,
    SigningBodyV2, MAX_POST_REFS, MAX_POST_TEXT, MAX_TAGS_V2, MAX_TAG_LEN, MAX_TITLE_V2,
    POST_DOMAIN,
};
pub use vote::{VoteRecord, VoteTarget, VOTE_DOMAIN};
