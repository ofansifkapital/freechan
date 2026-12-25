//! How a copy chooses between two records for the same thing.

use serde::Serialize;
use std::collections::BTreeMap;

/// Equal contents give equal bytes.
pub fn pack(record: &impl Serialize) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::ser::into_writer(record, &mut out).expect("infallible CBOR (Vec sink)");
    out
}

/// Copies compare this to see whether they differ.
pub fn digest(contents: &impl Serialize) -> [u8; 32] {
    *blake3::hash(&pack(contents)).as_bytes()
}

/// The higher rank wins. Between equal ranks the choice means nothing, but every copy must
/// make the same one, so the smaller bytes win.
pub fn replaces<R: Serialize + PartialEq, T: Ord>(
    new: &R,
    old: &R,
    rank: impl Fn(&R) -> T,
) -> bool {
    new != old
        && match rank(new).cmp(&rank(old)) {
            std::cmp::Ordering::Equal => pack(new) < pack(old),
            order => order.is_gt(),
        }
}

/// Adds a record, unless the one already there wins.
pub fn keep<K: Ord, R: Serialize + PartialEq, T: Ord>(
    map: &mut BTreeMap<K, R>,
    key: K,
    new: R,
    rank: impl Fn(&R) -> T,
) {
    if map.get(&key).is_none_or(|old| replaces(&new, old, rank)) {
        map.insert(key, new);
    }
}
