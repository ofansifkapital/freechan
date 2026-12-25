// WP4 page data loading (ADR 0037 D2's read map) — every page is a read
// of one or two contract states; no client-side aggregation beyond what
// the states already provide (0036 D6's read map).
//
//   home   → index (windowed 500, bump-order by last_activity)
//   tag    → tag-shard (deterministic id from the tag)
//   thread → index lookup (post 8-hex → thread_id; the index IS the
//            post→thread map — every admitted notice carries
//            reply_post_id + thread_id) + thread-shard content GET
//   user   → registry (name → author vk) → user-shard; sofiechan media
//            rule: OP images only, replies text-only (no media fetch)
//
// Pagination: ONE 20/page constant (Q3); slices are client-side — the
// shard GET always returns whole state (no server-side paging).

import type { V2Conn, BoardBootstrap } from "./conn";
import { boardBootstrap, bytes32FromB58, indexId, registryInstanceId, tagInstanceId, userShardIdOf, threadShardIdOf } from "./conn";
import { bytes32FromHex, type Bytes32 } from "./wire";
import {
  decodeIndexState,
  decodeTagState,
  decodeRegistryState,
  decodeUserShardState,
  authorVoteCounts,
  type NoticeClient,
  type IndexStateClient,
  type TagStateClient,
  type RawTombstoneNoticeClient,
} from "./states";
import { noticePlaceholderText } from "./tombstone";

/** ONE pagination constant (homepage, tag pages, profiles — Q3). */
export const PAGE_SIZE = 20;

// ─── Page data models ─────────────────────────────────────────────────

export interface ThreadCard {
  threadIdHex: string;
  title: string;
  tags: string[];
  excerpt: string;
  thumbHex: string | null; // media_key
  thumbHashHex: string | null; // integrity commitment for thumbHex
  replyCount: number;
  lastActivity: number;
}

/** Tag-page card: a ThreadCard plus the thread's reply notices as
 *  .tabbed rows (sofiechan tag-page parity, 2026-09-30). */
export interface TagCard extends ThreadCard {
  replies: {
    replyPostIdHex: string;
    preview: string;
    ts: number;
    /** placeholder ruling 2026-10-27: the row stays in place; its
     *  preview is the armored line (or "" when the marker does not
     *  verify — fail-closed renders nothing). */
    tombstoned?: boolean;
  }[];
}

export type PageData =
  | { kind: "home"; cards: TagCard[] }
  | { kind: "tag"; tag: string; cards: TagCard[]; verdict?: "no-such-tag" | "awaiting-content" }
  | {
      kind: "profile";
      name: string;
      authorHex: string | null; // null = claim not yet visible → plain text
      /** Raw author-level tally (R6/R7, math-free): winning record per
       *  voter targeting THIS author, from the user-shard's votes map. */
      authorVotes: { approve: number; disapprove: number };
      ops: (NoticeClient & {
        /** index-registry title (null while the descriptor is outside
         *  THIS node's registry view) */
        title: string | null;
        /** OP-media ref + integrity commitment from the registry descriptor
         *  (sofiechan profile parity: OP images preview, replies do not) */
        thumbHex: string | null;
        thumbHashHex: string | null;
        replyCount: number;
      })[];
      replies: (NoticeClient & {
        title: string | null;
        replyCount: number;
      })[];
    }
  | { kind: "thread"; threadIdHex: string | null; focusHex: string }
  | { kind: "notfound" };

// ─── Placeholder helpers (2026-10-27 ruling; pure — offline-gate driven) ─

export interface NoticeRow extends NoticeClient {
  tombstoned: boolean;
}

/** Substitute tombstoned notices' previews with their armored
 *  placeholder lines. A tombstoned post STAYS in every row and count
 *  (placeholder ruling — the vanish filters are gone); its preview
 *  becomes the verified armor line, or "" when the marker's signature
 *  does not verify (fail-closed: render nothing, never the content). */
export function noticesWithPlaceholders(
  list: NoticeClient[],
  tombstones: Map<string, RawTombstoneNoticeClient>,
): NoticeRow[] {
  return list.map((n) => {
    const marker = tombstones.get(n.replyPostIdHex);
    if (!marker) return { ...n, tombstoned: false };
    return {
      ...n,
      tombstoned: true,
      preview: noticePlaceholderText(n.replyPostIdHex, marker),
    };
  });
}

const tombstonedRow = (n: NoticeRow) => ({
  replyPostIdHex: n.replyPostIdHex,
  preview: n.preview,
  ts: n.ts,
  ...(n.tombstoned ? { tombstoned: true } : {}),
});

/** Homepage cards from a decoded index state (pure part of loadHome).
 *  Placeholder ruling: tombstoned replies keep their rows AND the
 *  count (replyCount = every notice in the window); a tombstoned OP
 *  keeps its listing ENTRY with the armored placeholder in the title
 *  slot and scrubbed excerpt/thumb (no registry-removal op exists). */
export function homeCardsFromIndex(st: IndexStateClient): TagCard[] {
  const cards: TagCard[] = [...st.threads.values()].map((c) => {
    const notices = noticesWithPlaceholders(
      st.notices.get(c.threadIdHex) ?? [],
      st.tombstones,
    );
    const replies = notices
      .filter((n) => n.action === "Reply")
      .sort((a, b) => a.ts - b.ts)
      .slice(-2)
      .map(tombstonedRow);
    const opMarker = st.tombstones.get(c.threadIdHex);
    const opGone = st.tombstoned.has(c.threadIdHex);
    return {
      ...c,
      title: opGone ? noticePlaceholderText(c.threadIdHex, opMarker) : c.title,
      excerpt: opGone ? "" : c.excerpt,
      thumbHex: opGone ? null : c.thumbHex,
      thumbHashHex: opGone ? null : c.thumbHashHex,
      replyCount: notices.length,
      replies,
    };
  });
  cards.sort((a, b) => b.lastActivity - a.lastActivity);
  return cards;
}

// ─── Homepage: index GET, window sorted by last_activity (bump-order) ─

export async function loadHome(conn: V2Conn): Promise<PageData> {
  const b = boardBootstrap();
  const st = decodeIndexState(await conn.getAndSubscribe(indexId(b)));
  // Homepage reply previews (sofiechan parity, user's 1.0 rule): the most
  // recent 2 replies per entry, DISPLAYED conversation-order (oldest
  // first) — sofiechan's measured homepage shape ('4d ago' then '17h
  // ago'). The index state already carries the notice window; this is
  // pure client-side rendering (minimal-contracts dictum). Tombstone
  // placeholder substitution lives in homeCardsFromIndex (pure, gated).
  return { kind: "home", cards: homeCardsFromIndex(st) };
}

/** Tag-page cards from a decoded tag shard (pure part of loadTagPage).
 *  Placeholder ruling: the shard's tombstoned replies keep their rows
 *  AND the count; a tombstoned OP keeps its entry with the armored
 *  placeholder in the title slot, scrubbed excerpt/thumb. */
export function tagCardsFromTagState(st: TagStateClient): TagCard[] {
  const cards: TagCard[] = [...st.threads.values()].map((d) => {
    const notices = noticesWithPlaceholders(
      st.notices.get(d.threadIdHex) ?? [],
      st.tombstones,
    );
    // sofiechan tag-page parity (2026-09-30, /t/life/ measurement): each
    // entry carries its thread's reply notices as indented .tabbed rows
    // under the OP block (conversation order, oldest first — the same
    // shape the profile page's own-thread replies use). Reply notices
    // only; the OP notice is the card itself.
    const replies = notices
      .filter((n) => n.action === "Reply")
      .sort((a, b2) => a.ts - b2.ts)
      .slice(0, 3)
      .map(tombstonedRow);
    // OP preview: sofiechan tag entries show the OP's opening text under
    // the title (measured /t/life/ 2026-09-30). The shard descriptor has
    // no excerpt, but the thread's Op notice carries the OP text — use it.
    // Tombstoned OP: the title slot becomes the armored placeholder and
    // the OP-derived excerpt goes (the ENTRY stays; counts unchanged).
    const opNotice = notices.find((n) => n.action === "Op");
    const opMarker = st.tombstones.get(d.threadIdHex);
    const opGone = st.tombstoned.has(d.threadIdHex);
    return {
      threadIdHex: d.threadIdHex,
      title: opGone ? noticePlaceholderText(d.threadIdHex, opMarker) : d.title,
      tags: d.tags,
      excerpt: opGone ? "" : opNotice ? opNotice.preview : "",
      thumbHex: opGone ? null : d.thumbHex,
      thumbHashHex: opGone ? null : d.thumbHashHex,
      replyCount: notices.length,
      lastActivity: latestNoticeTs(st.notices, d.threadIdHex),
      replies,
    };
  });
  cards.sort((a, b2) => b2.lastActivity - a.lastActivity);
  return cards;
}

// ─── Tag page: tag-shard GET (deterministic id) ───────────────────────

export async function loadTagPage(
  conn: V2Conn,
  tag: string,
): Promise<PageData> {
  const b = boardBootstrap();
  const shardId = tagInstanceId(b, tag);
  const st = decodeTagState(await conn.getAndSubscribe(shardId));
  return { kind: "tag", tag, cards: tagCardsFromTagState(st) };
}

function latestNoticeTs(
  notices: Map<string, NoticeClient[]>,
  threadIdHex: string,
): number {
  const list = notices.get(threadIdHex) ?? [];
  let max = 0;
  for (const n of list) if (n.ts > max) max = n.ts;
  return max;
}

// ─── Thread: post 8-hex → thread resolution (index IS the map) ────────

export interface ThreadResolution {
  /** null = post not found in index window/registry → "post not found" */
  threadIdHex: string | null;
  shardInstanceId: string | null;
}

/**
 * Resolve `#/p/<8-hex>` → its thread. The OP's own short hex IS the
 * thread's addressable identity (thread_id = post_id =
 * BLAKE3(POST_DOMAIN ‖ OP signing bytes); display hex = first 8 bytes
 * of the 32-byte id, the same post_hex mapping the tombstone armor
 * uses). Steps:
 *   1. index: match the hex against window entries (OP hex) and notices
 *      (reply_post_id → thread_id) — one local lookup;
 *   2. fall back to the registry (deep links to old threads — the
 *      registry never forgets; its descriptors carry no previews);
 *   3. neither → null ("post not found" — 0021 D5's self-healing view;
 *      state re-renders on arrival).
 */
export async function resolveThread(
  conn: V2Conn,
  postHex: string,
): Promise<ThreadResolution> {
  const b = boardBootstrap();
  const st = decodeIndexState(await conn.getState(indexId(b)));
  // 1a. the hex may BE a thread's OP (registry match — permanent)
  for (const d of st.registry) {
    if (d.threadIdHex.startsWith(postHex)) {
      return {
        threadIdHex: d.threadIdHex,
        shardInstanceId: threadShardIdOf(
          b,
          bytes32FromHex(d.threadIdHex),
          registryIdBytes(b),
        ),
      };
    }
  }
  // 1b. index notices: reply_post_id hex → containing thread
  for (const [threadIdHex, list] of st.notices) {
    for (const n of list) {
      if (n.replyPostIdHex.startsWith(postHex)) {
        return {
          threadIdHex,
          shardInstanceId: threadShardIdOf(
            b,
            bytes32FromHex(threadIdHex),
            registryIdBytes(b),
          ),
        };
      }
    }
  }
  // 2. registry fallback (outside the window — deep link to an old thread)
  for (const d of st.registry) {
    if (d.threadIdHex.startsWith(postHex)) {
      return { threadIdHex: d.threadIdHex, shardInstanceId: null };
    }
  }
  return { threadIdHex: null, shardInstanceId: null };
}

// ─── Profile: registry (name → vk) → user-shard ───────────────────────

export async function loadProfile(
  conn: V2Conn,
  name: string,
): Promise<PageData> {
  const b = boardBootstrap();
  const claims = decodeRegistryState(await conn.getState(registryInstanceId(b)));
  let authorHex: string | null = null;
  for (const [vkHex, claimedName] of claims) {
    if (claimedName === name) {
      authorHex = vkHex;
      break;
    }
  }
  if (!authorHex) {
    // transient window: claim filed but not visible in THIS node's
    // registry state — render name as plain text, no shard GET (D2).
    return {
      kind: "profile", name, authorHex: null, ops: [], replies: [],
      authorVotes: { approve: 0, disapprove: 0 },
    };
  }
  const vkBytes = bytes32FromHex(authorHex);
  const shardId = userShardIdOf(b, vkBytes);
  // The user-shard state carries BOTH the subject's notices and the
  // author-level vote tally (R6/R7) — one GET, decoded once.
  const shard = decodeUserShardState(await conn.getAndSubscribe(shardId));
  const notices = shard.notices;
  // Index-backed enrichment (0036 D1/D5): the user-shard notices carry
  // only {thread_id, post_id, ts, preview} — no title, no reply count.
  // The index's registry (10k descriptors) + notice window hold both, and
  // the profile page must render titles (sofiechan parity): look each
  // notice's thread up in the index state.
  const idx = decodeIndexState(await conn.getAndSubscribe(indexId(b)));
  const registryByThread = new Map(idx.registry.map((d) => [d.threadIdHex, d]));
  const noticesByThread = idx.notices;
  // Placeholder ruling (2026-10-27, supersedes the vanish filter): the
  // subject's tombstoned posts render AS placeholders in their slots —
  // marker knowledge unions BOTH ledgers (either may hold the copy
  // first; the records are byte-identical). Per-thread counts derive
  // from the FULL notice sets — counts keep placeholder posts.
  const tombstones = new Map([...idx.tombstones, ...shard.tombstones]);
  const liveCountOf = (threadIdHex: string): number =>
    (noticesByThread.get(threadIdHex) ?? []).length;
  const ops = noticesWithPlaceholders(
    notices.filter((n) => n.action === "Op"),
    tombstones,
  ).map((n) => ({
    ...n,
    // tombstoned OP: the armored placeholder moves into the title slot
    // (and the preview slot blanks — the entry itself stays); thumb
    // never renders from a tombstoned post.
    title: n.tombstoned
      ? n.preview
      : registryByThread.get(n.threadIdHex)?.title ?? null,
    thumbHex: n.tombstoned
      ? null
      : registryByThread.get(n.threadIdHex)?.thumbHex ?? null,
    thumbHashHex: n.tombstoned
      ? null
      : registryByThread.get(n.threadIdHex)?.thumbHashHex ?? null,
    ...(n.tombstoned ? { preview: "" } : {}),
    replyCount: liveCountOf(n.threadIdHex),
  }));
  const replies = noticesWithPlaceholders(
    notices.filter((n) => n.action === "Reply"),
    tombstones,
  ).map((n) => ({
    ...n,
    title: registryByThread.get(n.threadIdHex)?.title ?? null,
    replyCount: liveCountOf(n.threadIdHex),
  }));
  return {
    kind: "profile",
    name,
    authorHex,
    authorVotes: authorVoteCounts(shard.votes, authorHex),
    ops,
    replies,
  };
}

function registryIdBytes(b: BoardBootstrap): Bytes32 {
  // t_702c638c: thread-shard params bind the bootstrap registry — WP3
  // name binding plus the vote claim gate ride the same related state —
  // so resolution derives registry-bound shard ids (Literal-None ids
  // resolve pre-gate instances that no longer receive deltas).
  return bytes32FromB58(b.registry_instance_b58);
}
