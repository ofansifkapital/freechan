//! How single changes are checked and added.

use crate::defs::{tag_body, valid_tag, MAX_EXCERPT_LEN, MAX_TAGS, MAX_TITLE_LEN};
use crate::{
    AddTag, BumpBanEpoch, IndexState, RemoveTag, TagState, ThreadDescriptor, ThreadEntry,
    REGISTRY_CAP, TAG_NOTICE_WINDOW, TAG_THREADS_CAP, WINDOW_SIZE,
};
use freechan_common::v2::{PostNotice, RegisterThread};

fn invalid(e: &str) -> String {
    e.to_string()
}

pub fn index_register(st: &mut IndexState, rt: &RegisterThread) -> Result<(), String> {
    rt.verify().map_err(|e| invalid(&e))?;
    if st.bans.contains(&rt.author) {
        return Err(invalid("author is board-banned"));
    }
    // The first registration of a thread stays.
    if st.registry.iter().any(|d| d.thread_id == rt.thread_id) {
        return Ok(());
    }
    if rt.tags.is_empty() {
        return Err(invalid("every thread carries at least one tag"));
    }
    for t in &rt.tags {
        if !st.tags.iter().any(|k| k == t) {
            return Err(invalid(&format!("tag `{t}` not in the curated registry")));
        }
    }
    if rt.tags.len() > MAX_TAGS {
        return Err(invalid("tag cap"));
    }
    if rt.title.is_empty() || rt.title.len() > MAX_TITLE_LEN {
        return Err(invalid("title length"));
    }
    if rt.excerpt.len() > MAX_EXCERPT_LEN {
        return Err(invalid("excerpt length"));
    }
    if st.registry.len() >= REGISTRY_CAP {
        return Err(invalid("registry full (10,000; hard cap, no eviction)"));
    }
    st.registry.push(ThreadDescriptor {
        thread_id: rt.thread_id,
        title: rt.title.clone(),
        tags: rt.tags.clone(),
        thumb: rt.thumb,
        thumb_hash: rt.thumb_hash,
    });
    // A fixed order, so that equal contents are equal bytes.
    st.registry.sort_by_key(|d| d.thread_id);
    let entry = ThreadEntry {
        thread_id: rt.thread_id,
        title: rt.title.clone(),
        tags: rt.tags.clone(),
        excerpt: rt.excerpt.clone(),
        thumb: rt.thumb,
        thumb_hash: rt.thumb_hash,
        reply_count: 0,
        last_activity: rt.ts,
    };
    st.threads.insert(rt.thread_id, entry);
    enforce_index_window(st);
    Ok(())
}

/// Keeps the threads with the newest activity.
pub(crate) fn enforce_index_window(st: &mut IndexState) {
    while st.threads.len() > WINDOW_SIZE {
        let victim = st
            .threads
            .iter()
            .min_by_key(|(_, e)| e.last_activity)
            .map(|(k, _)| *k)
            .expect("len > 0");
        st.threads.remove(&victim);
        st.notices.remove(&victim);
    }
}

pub fn index_notice(st: &mut IndexState, n: &PostNotice) -> Result<(), String> {
    n.verify().map_err(|e| invalid(&e))?;
    if st.bans.contains(&n.author) {
        return Err(invalid("author is board-banned"));
    }
    if !st.threads.contains_key(&n.thread_id) {
        return Err(invalid("notice for an unregistered thread"));
    }
    let slot = st.notices.entry(n.thread_id).or_default();
    if slot.iter().any(|m| m.reply_post_id == n.reply_post_id) {
        return Ok(());
    }
    slot.push(n.clone());
    // A fixed order, so that equal contents are equal bytes.
    slot.sort_by_key(|m| m.reply_post_id);
    let entry = st.threads.get_mut(&n.thread_id).expect("checked");
    entry.reply_count = slot.len() as u32;
    entry.last_activity = entry.last_activity.max(n.ts);
    enforce_index_window(st);
    Ok(())
}

pub fn admin_add_tag(
    st: &mut IndexState,
    admin: &ed25519_dalek::VerifyingKey,
    t: &AddTag,
) -> Result<(), String> {
    admin
        .verify_strict(&tag_body(&t.tag, true), &t.signature)
        .map_err(|_| invalid("AddTag signature invalid"))?;
    if !valid_tag(&t.tag) {
        return Err(invalid("invalid tag charset/length"));
    }
    if !st.tags.contains(&t.tag) {
        st.tags.push(t.tag.clone());
        st.tags.sort();
        st.tags_version += 1;
    }
    Ok(())
}

pub fn admin_remove_tag(
    st: &mut IndexState,
    admin: &ed25519_dalek::VerifyingKey,
    t: &RemoveTag,
) -> Result<(), String> {
    admin
        .verify_strict(&tag_body(&t.tag, false), &t.signature)
        .map_err(|_| invalid("RemoveTag signature invalid"))?;
    if let Some(pos) = st.tags.iter().position(|k| k == &t.tag) {
        st.tags.remove(pos);
        st.tags_version += 1;
    }
    Ok(())
}

pub fn admin_bump_ban_epoch(
    st: &mut IndexState,
    admin: &ed25519_dalek::VerifyingKey,
    b: &BumpBanEpoch,
) -> Result<(), String> {
    admin
        .verify_strict(&b.signing_bytes(), &b.signature)
        .map_err(|_| invalid("BumpBanEpoch signature invalid"))?;
    if b.epoch > st.ban_epoch {
        st.ban_epoch = b.epoch;
        for a in &b.add_bans {
            st.bans.insert(*a);
        }
    }
    Ok(())
}

pub fn tag_register(st: &mut TagState, tag: &str, rt: &RegisterThread) -> Result<(), String> {
    rt.verify().map_err(|e| invalid(&e))?;
    if !rt.tags.iter().any(|t| t == tag) {
        return Err(invalid("thread is not registered under this tag"));
    }
    if st.threads.contains_key(&rt.thread_id) {
        return Ok(());
    }
    if st.threads.len() >= TAG_THREADS_CAP {
        let victim = st
            .threads
            .keys()
            .map(|id| {
                (
                    *id,
                    st.notices
                        .get(id)
                        .and_then(|v| v.first())
                        .map(|n| n.ts)
                        .unwrap_or(i64::MIN),
                )
            })
            .min_by_key(|(_, ts)| *ts)
            .map(|(id, _)| id);
        if let Some(v) = victim {
            st.threads.remove(&v);
            st.notices.remove(&v);
        }
    }
    st.threads.insert(
        rt.thread_id,
        ThreadDescriptor {
            thread_id: rt.thread_id,
            title: rt.title.clone(),
            tags: rt.tags.clone(),
            thumb: rt.thumb,
            thumb_hash: rt.thumb_hash,
        },
    );
    Ok(())
}

pub fn tag_notice(st: &mut TagState, n: &PostNotice) -> Result<(), String> {
    n.verify().map_err(|e| invalid(&e))?;
    if !st.threads.contains_key(&n.thread_id) {
        return Err(invalid("notice before registration; re-relay"));
    }
    let slot = st.notices.entry(n.thread_id).or_default();
    if slot.iter().any(|m| m.reply_post_id == n.reply_post_id) {
        return Ok(());
    }
    slot.push(n.clone());
    slot.sort_by_key(|m| std::cmp::Reverse(m.ts));
    slot.truncate(TAG_NOTICE_WINDOW);
    Ok(())
}

pub fn index_tombstone(
    st: &mut IndexState,
    admin: &ed25519_dalek::VerifyingKey,
    t: &freechan_common::v2::TombstoneNotice,
) -> Result<(), String> {
    t.verify(admin).map_err(|e| invalid(&e))?;
    freechan_common::v2::TombstoneNotice::union_into(&mut st.tombstoned, t);
    Ok(())
}

pub fn tag_tombstone(
    st: &mut TagState,
    admin: &ed25519_dalek::VerifyingKey,
    t: &freechan_common::v2::TombstoneNotice,
) -> Result<(), String> {
    t.verify(admin).map_err(|e| invalid(&e))?;
    freechan_common::v2::TombstoneNotice::union_into(&mut st.tombstoned, t);
    Ok(())
}

/// A short digest that copies compare to see whether they differ. It misses a note
/// that is not newer than the last activity in its thread.
pub fn index_summary(st: &IndexState) -> Vec<u8> {
    let mut buckets = vec![[0u8; 8]; 16];
    for (id, e) in &st.threads {
        let b = (id[0] as usize) % 16;
        for i in 0..8 {
            buckets[b][i] ^= id[i];
            buckets[b][i] ^= (e.last_activity >> (i * 8)) as u8;
        }
    }
    let mut out = Vec::with_capacity(16 * 8 + 8 + 8 + 8);
    for b in buckets {
        out.extend_from_slice(&b);
    }
    let mut rd = [0u8; 8];
    for d in &st.registry {
        for (i, r) in rd.iter_mut().enumerate() {
            *r ^= d.thread_id[i];
        }
    }
    out.extend_from_slice(&rd);
    out.extend_from_slice(&st.ban_epoch.to_le_bytes());
    out.extend_from_slice(&st.tags_version.to_le_bytes());
    for id in st.tombstoned.keys() {
        out.extend_from_slice(id);
    }
    out
}

/// Like `index_summary`, but it misses every note.
pub fn tag_summary(st: &TagState) -> Vec<u8> {
    let mut buckets = vec![[0u8; 8]; 16];
    for id in st.threads.keys() {
        let b = (id[0] as usize) % 16;
        for i in 0..8 {
            buckets[b][i] ^= id[i];
        }
    }
    let mut out = Vec::new();
    for b in buckets {
        out.extend_from_slice(&b);
    }
    for id in st.tombstoned.keys() {
        out.extend_from_slice(id);
    }
    out
}
