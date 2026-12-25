//! How a copy chooses between two records for the same thing.

use serde::Serialize;
use std::collections::BTreeMap;

/// Equal contents give equal bytes.
pub fn pack(record: &impl Serialize) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::ser::into_writer(record, &mut out).expect("infallible CBOR (Vec sink)");
    out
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

/// Puts a record in a place that holds one, unless the one already there wins.
pub fn replace<R: Serialize + PartialEq, T: Ord>(
    place: &mut Option<R>,
    new: Option<R>,
    rank: impl Fn(&R) -> T,
) {
    if let Some(new) = new {
        if place.as_ref().is_none_or(|old| replaces(&new, old, rank)) {
            *place = Some(new);
        }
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

/// Keeps only the first records of each group, by their rank.
pub fn keep_first<K: Ord + Copy, R, G: Ord, T: Ord>(
    map: &mut BTreeMap<K, R>,
    limit: usize,
    group: impl Fn(&R) -> G,
    rank: impl Fn(&R) -> T,
) {
    let mut order: Vec<(T, K)> = map.iter().map(|(key, r)| (rank(r), *key)).collect();
    order.sort();
    let mut seen = BTreeMap::new();
    for (_, key) in order {
        let count = seen.entry(group(&map[&key])).or_insert(0);
        *count += 1;
        if *count > limit {
            map.remove(&key);
        }
    }
}

/// Decides about a record from its bytes, with the place where it is filed.
pub type Wanted<'a> = &'a mut dyn FnMut(&[u8]) -> bool;

pub fn retain<K: Ord + Serialize, R: Serialize>(map: &mut BTreeMap<K, R>, wanted: Wanted) {
    map.retain(|key, record| wanted(&pack(&(key, record))));
}

pub fn retain_one<R: Serialize>(place: &mut Option<R>, wanted: Wanted) {
    place.take_if(|record| !wanted(&pack(record)));
}
