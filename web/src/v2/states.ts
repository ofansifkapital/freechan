// WP4 state decoders (ADR 0037 D2) — decode the four contract states
// the client reads: index (window + registry), tag-shard, name-registry,
// user-shard.
//
// KEY FACT (verified empirically against ciborium, /tmp/wp4vec
// stateshape probe): ciborium serializes BTreeMap<[u8;32], T> as a CBOR
// MAP whose keys are 32-element INT ARRAYS (`a1 98 20 07..07`), not
// byte strings — serde's fixed-array impl. cbor-x's default decoder
// (mapsAsObjects: true) throws on array keys ("Invalid property name
// type object"), so state decoding uses a Decoder with
// { mapsAsObjects: false } and normalizes each 32-int-array key to a
// hex string. Delta ENCODING (the other direction) stays cbor-x plain
// — proven by the wp4vec vectors.
//
// Option<T> encodes transparently (Some(x) = x, None = null), and
// fields with #[serde(default)] are ABSENT when empty — all handled by
// the optional-chaining below.

import { decode as _decodeUnused } from "cbor-x";
import { Decoder } from "cbor-x";
import { bytes32FromHex, postIdFromSigningBytes, type SigningBodyV2 } from "./wire";

const stateDecoder = new Decoder({ mapsAsObjects: false });

// ─── Helpers ──────────────────────────────────────────────────────────
/**
 * Coerce a wire numeric to a JS number. ciborium encodes u64 fields
 * (timestamps, counters) as 8-byte CBOR uints, which cbor-x decodes as
 * BigInt EVEN for small values — arithmetic on them throws "can't convert
 * BigInt to number". Every numeric crossing this boundary goes through
 * here.
 */
function num(v: unknown): number {
  return typeof v === "bigint" ? Number(v) : (v as number) ?? 0;
}

/** 32-int array (or Uint8Array) → 64-char hex. */
export function key32Hex(k: ArrayLike<number>): string {
  let s = "";
  for (let i = 0; i < 32; i++) s += (k[i] ?? 0).toString(16).padStart(2, "0");
  return s;
}

function bytes32Hex(b: ArrayLike<number> | null | undefined): string | null {
  if (!b) return null;
  let s = "";
  for (let i = 0; i < 32; i++) s += (b[i] ?? 0).toString(16).padStart(2, "0");
  return s;
}

/** CBOR map (Map with array-of-32 keys) → Map<hex, V>. */
function mapBy32<T>(m: unknown): Map<string, T> {
  const out = new Map<string, T>();
  if (m instanceof Map) {
    for (const [k, v] of m as Map<ArrayLike<number>, T>) {
      out.set(key32Hex(k), v);
    }
  }
  return out;
}

/**
 * Root-state normalize: with mapsAsObjects:false, cbor-x returns EVERY
 * CBOR map as a Map — including text-keyed structs the decoders read as
 * objects ("op"/"body"/…). Recursively: text-keyed maps → plain objects
 * (values recursed); array-of-32-keyed maps (BTreeMap<[u8;32], T>) stay
 * Maps but with recursed values (mapBy32 + toPostV2 rely on that);
 * arrays recurse element-wise. Scalar leaves unchanged.
 */
function objOf<T>(v: unknown): T {
  if (v instanceof Map) {
    let textKeys = 0;
    for (const k of v.keys()) if (typeof k === "string") textKeys++;
    if (textKeys > 0) {
      const out: Record<string, unknown> = {};
      for (const [k, val] of v) out[k as string] = objOf(val);
      return out as T;
    }
    const out = new Map<unknown, unknown>();
    for (const [k, val] of v) out.set(k, objOf(val));
    return out as T;
  }
  if (Array.isArray(v)) return v.map(objOf) as T;
  return v as T;
}

/** Root decode + normalize (the decode* entries use this). */
function decodeObj<T>(bytes: Uint8Array): T {
  return objOf<T>(stateDecoder.decode(bytes));
}

/**
 * ModeState unwrap: defs.rs ModeState is a serde externally-tagged enum —
 * {"Index": {…}} or {"Tag": {…}} (verified live: index state head is
 * `a1 65 4x 6e 64 65 78` = map(1), key "Index"). ThreadShardState has no
 * wrapper (plain struct). Returns the inner map/object unchanged when
 * no variant key matches (future-proof).
 */
function unwrapMode<T>(v: T): T {
  if (v instanceof Map) {
    for (const k of ["Index", "Tag"]) {
      if (v.has(k)) return objOf<T>(v.get(k));
    }
  } else if (v && typeof v === "object" && !Array.isArray(v)) {
    for (const k of ["Index", "Tag"]) {
      if (k in (v as Record<string, unknown>)) return objOf<T>((v as Record<string, unknown>)[k] as T);
    }
  }
  return v;
}

// ─── Notice (raw contract form → client form) ─────────────────────────

export interface NoticeClient {
  threadIdHex: string;
  replyPostIdHex: string;
  authorHex: string;
  ts: number;
  action: "Op" | "Reply";
  preview: string;
}

interface RawNotice {
  thread_id: number[];
  reply_post_id: number[];
  author: number[];
  ts: number;
  action: "Op" | "Reply";
  preview: string;
}

function toNotice(n: RawNotice): NoticeClient {
  return {
    threadIdHex: key32Hex(n.thread_id),
    replyPostIdHex: key32Hex(n.reply_post_id),
    authorHex: key32Hex(n.author),
    ts: num(n.ts),
    action: n.action,
    preview: n.preview,
  };
}

// ─── Index state (defs.rs IndexState) ─────────────────────────────────

export interface ThreadEntryClient {
  threadIdHex: string;
  title: string;
  tags: string[];
  excerpt: string;
  thumbHex: string | null;
  thumbHashHex: string | null;
  replyCount: number;
  lastActivity: number;
}

export interface ThreadDescriptorClient {
  threadIdHex: string;
  title: string;
  tags: string[];
  thumbHex: string | null;
  thumbHashHex: string | null;
}

export interface IndexStateClient {
  tags: string[];
  banEpoch: number;
  /** homepage window: thread_id hex → entry */
  threads: Map<string, ThreadEntryClient>;
  /** notices per thread (preview derivation source) */
  notices: Map<string, NoticeClient[]>;
  /** every registered thread (10k, no eviction) */
  registry: ThreadDescriptorClient[];
  banSet: Set<string>;
  /** admin tombstone markers (t_92b0c37c): post_id hex set — the
   *  render-side marker set for every preview surface (listing, tag
   *  pages, profiles). Stored notices stay; placeholder ruling
   *  (2026-10-27) renders the armored placeholder in place. */
  tombstoned: Set<string>;
  /** post hex → the stored fan-out TombstoneNotice copy (reason +
   *  admin signature) — what the placeholder renders from. */
  tombstones: Map<string, RawTombstoneNoticeClient>;
}

export function decodeIndexState(bytes: Uint8Array): IndexStateClient {
  // Born-empty instance hosting: a freshly PUT index/tag shard serializes
  // a 0-byte state until its first delta — decode to the empty shape.
  // Sibling guards: decodeTagState/decodeRegistryState/decodeUserShardState/
  // decodeThreadShardState (same lesson, same fix).
  if (!bytes || bytes.length === 0) {
    return {
      tags: [], banEpoch: 0, threads: new Map(), notices: new Map(),
      registry: [], banSet: new Set(), tombstoned: new Set(),
      tombstones: new Map(),
    };
  }
  // ModeState on the wire is the externally-tagged enum {"Index": {...}}.
  const raw = unwrapMode(decodeObj(bytes)) as {
    tags?: string[];
    ban_epoch?: number;
    threads?: Map<ArrayLike<number>, RawThreadEntry>;
    notices?: Map<ArrayLike<number>, RawNotice[]>;
    registry?: RawThreadDescriptor[];
    bans?: ArrayLike<number>[];
    tombstoned?: Map<ArrayLike<number>, unknown>;
  };
  const threads = new Map<string, ThreadEntryClient>();
  for (const [k, eRaw] of mapBy32(raw.threads)) {
    const e = eRaw as RawThreadEntry;
    threads.set(k, {
      threadIdHex: k,
      title: e.title,
      tags: e.tags ?? [],
      excerpt: e.excerpt,
      thumbHex: bytes32Hex(e.thumb),
      thumbHashHex: bytes32Hex(e.thumb_hash),
      replyCount: num(e.reply_count),
      lastActivity: num(e.last_activity),
    });
  }
  const notices = new Map<string, NoticeClient[]>();
  for (const [k, list] of mapBy32(raw.notices) as Map<string, RawNotice[]>) {
    notices.set(k, (list ?? []).map(toNotice));
  }
  const registry = ((raw.registry ?? []) as RawThreadDescriptor[]).map((d) => ({
    threadIdHex: key32Hex(d.thread_id),
    title: d.title,
    tags: d.tags ?? [],
    thumbHex: bytes32Hex(d.thumb),
    thumbHashHex: bytes32Hex(d.thumb_hash),
  }));
  const banSet = new Set<string>((raw.bans ?? []).map(key32Hex));
  // Tombstone ledger (t_92b0c37c + the 2026-10-27 placeholder ruling):
  // keys are the marker set; the VALUES (TombstoneNotice copies) carry
  // the reason + admin signature the placeholder renders from.
  const tombstones = decodeTombstoneNotices(
    raw.tombstoned as Map<ArrayLike<number>, unknown> | undefined,
  );
  return {
    tags: raw.tags ?? [],
    banEpoch: num(raw.ban_epoch),
    threads,
    notices,
    registry,
    banSet,
    tombstoned: new Set(tombstones.keys()),
    tombstones,
  };
}

interface RawThreadEntry {
  thread_id: number[];
  title: string;
  tags: string[];
  excerpt: string;
  thumb: number[] | null;
  thumb_hash?: number[] | null;
  reply_count: number;
  last_activity: number;
}

interface RawThreadDescriptor {
  thread_id: number[];
  title: string;
  tags: string[];
  thumb: number[] | null;
  thumb_hash?: number[] | null;
}

// ─── Tag state (defs.rs TagState) ─────────────────────────────────────

export interface TagStateClient {
  threads: Map<string, ThreadDescriptorClient>;
  notices: Map<string, NoticeClient[]>;
  /** admin tombstone markers (t_92b0c37c): post_id hex set */
  tombstoned: Set<string>;
  /** post hex → stored TombstoneNotice copy (the placeholder's body) */
  tombstones: Map<string, RawTombstoneNoticeClient>;
}

export function decodeTagState(bytes: Uint8Array): TagStateClient {
  // Born-empty instance hosting (ADR 0036 tag lifecycle): a freshly PUT
  // tag shard serializes a 0-byte state until its first delta — cbor-x
  // throws on 0 bytes ('Unexpected end of CBOR data'). The empty state IS
  // a hosted state: decode to the born-empty shape, never throw.
  if (!bytes || bytes.length === 0) {
    return { threads: new Map(), notices: new Map(), tombstoned: new Set(), tombstones: new Map() };
  }
  // ModeState on the wire is the externally-tagged enum {"Tag": {...}}.
  const raw = unwrapMode(decodeObj(bytes)) as {
    threads?: Map<ArrayLike<number>, RawThreadDescriptor>;
    notices?: Map<ArrayLike<number>, RawNotice[]>;
    tombstoned?: Map<ArrayLike<number>, unknown>;
  };
  const threads = new Map<string, ThreadDescriptorClient>();
  for (const [k, dRaw] of mapBy32(raw.threads) as Map<string, RawThreadDescriptor>) {
    const d = dRaw as RawThreadDescriptor;
    threads.set(k, {
      threadIdHex: k,
      title: d.title,
      tags: d.tags ?? [],
      thumbHex: bytes32Hex(d.thumb),
      thumbHashHex: bytes32Hex(d.thumb_hash),
    });
  }
  const notices = new Map<string, NoticeClient[]>();
  for (const [k, list] of mapBy32(raw.notices) as Map<string, RawNotice[]>) {
    notices.set(k, (list ?? []).map(toNotice));
  }
  const tombstones = decodeTombstoneNotices(
    raw.tombstoned as Map<ArrayLike<number>, unknown> | undefined,
  );
  return { threads, notices, tombstoned: new Set(tombstones.keys()), tombstones };
}

// ─── Name registry (lib.rs RegistryState) ─────────────────────────────

export function decodeRegistryState(bytes: Uint8Array): Map<string, string> {
  if (!bytes || bytes.length === 0) return new Map(); // born-empty hosting
  const raw = decodeObj(bytes) as {
    claims?: Map<ArrayLike<number>, { name: string }>;
  };
  const claims = new Map<string, string>();
  for (const [k, vRaw] of mapBy32(raw.claims) as Map<string, { name: string }>) {
    claims.set(k, (vRaw as { name: string }).name);
  }
  return claims;
}

// ─── User shard (lib.rs UserShardState) ───────────────────────────────

/** Decoded user-shard state: the subject's activity notices PLUS the
 *  author-vote tally (R6/R7). The votes map is written by OTHER admitted
 *  members about this shard's subject — the one legitimate cross-member
 *  write — and is keyed exactly like the thread-shard tally
 *  (voter → target key → record, highest-ts-wins per pair). */
export interface UserShardClient {
  notices: NoticeClient[];
  /** voter hex → target-key hex → record */
  votes: Map<string, Map<string, RawVoteRecordClient>>;
  /** admin tombstone markers (t_92b0c37c): post_id hex set — the
   *  subject's tombstoned posts stay in notices; profiles render the
   *  placeholder in their slot (2026-10-27 ruling). */
  tombstoned: Set<string>;
  /** post hex → stored TombstoneNotice copy (the placeholder's body) */
  tombstones: Map<string, RawTombstoneNoticeClient>;
}

export function decodeUserShardState(bytes: Uint8Array): UserShardClient {
  // Born-empty hosting: a freshly PUT user-shard serializes 0 bytes until
  // its first delta — decode to the born-empty shape, never throw (the
  // decodeTagState/decodeRegistryState family lesson).
  if (!bytes || bytes.length === 0) {
    return { notices: [], votes: new Map(), tombstoned: new Set(), tombstones: new Map() };
  }
  const raw = decodeObj(bytes) as {
    notices?: RawNotice[];
    votes?: Map<ArrayLike<number>, Map<ArrayLike<number>, RawVoteRecordClient>>;
    tombstoned?: Map<ArrayLike<number>, unknown>;
  };
  // Author-vote tally: ts rides through num() (i64 decode boundary — one
  // uncoerced BigInt wedges the cascade), same as the thread-shard leg.
  const votes = new Map<string, Map<string, RawVoteRecordClient>>();
  for (const [voter, inner] of mapBy32(raw.votes ?? new Map()) as Map<string, Map<ArrayLike<number>, RawVoteRecordClient>>) {
    const dec = new Map<string, RawVoteRecordClient>();
    for (const [k, v] of mapBy32(inner ?? new Map()) as unknown as Map<string, RawVoteRecordClient>) {
      dec.set(k, { ...v, ts: num(v.ts) });
    }
    votes.set(voter, dec);
  }
  const tombstones = decodeTombstoneNotices(
    raw.tombstoned as Map<ArrayLike<number>, unknown> | undefined,
  );
  return { notices: (raw.notices ?? []).map(toNotice), votes, tombstoned: new Set(tombstones.keys()), tombstones };
}

// ─── Thread shard (lib.rs ThreadShardState) ───────────────────────────

interface RawPostV2 {
  body: {
    author: ArrayLike<number>;
    author_name?: string | null;
    timestamp: number;
    content: string;
    title?: string | null;
    tags: string[];
    media?: { media_key: ArrayLike<number>; image_hash: ArrayLike<number> } | null;
    post_refs?: ArrayLike<number>[];
  };
  signature: ArrayLike<number>;
  credential: unknown;
  author_name?: string | null;
}

/** TS mirror of a decoded PostV2 with hex-normalized keys. */
export interface PostV2Client {
  body: {
    authorHex: string;
    authorName: string | null;
    timestamp: number;
    content: string;
    title: string | null;
    tags: string[];
    media: { mediaKeyHex: string; imageHashHex: string } | null;
    /** quoted posts: "post.thread" hex pairs (v2 PostRef) */
    postRefPairs: { post: string; thread: string }[];
  };
  signature: Uint8Array;
  credential: unknown;
}

function toPostV2(raw: RawPostV2): PostV2Client {
  const b = raw.body;
  return {
    body: {
      authorHex: key32Hex(b.author),
      authorName: b.author_name ?? null,
      timestamp: num(b.timestamp),
      content: b.content,
      title: b.title ?? null,
      tags: b.tags ?? [],
      media: b.media
        ? {
            mediaKeyHex: bytes32Hex(b.media.media_key) ?? "",
            imageHashHex: bytes32Hex(b.media.image_hash) ?? "",
          }
        : null,
      postRefPairs: (b.post_refs ?? []).map((r) => ({
      post: key32Hex((r as unknown as { post_id: ArrayLike<number> }).post_id),
      thread: key32Hex((r as unknown as { thread_id: ArrayLike<number> }).thread_id),
    })),
    },
    signature: new Uint8Array(raw.signature as Uint8Array),
    credential: raw.credential,
  };
}

export interface ThreadShardClient {
  op: PostV2Client | null;
  /** full 64-hex post_id of the OP ("" in a born-unpublished state) */
  opHex: string;
  /** post_id hex → reply */
  replies: Map<string, PostV2Client>;
  closed: boolean;
  /** author hex → banned (ban_epoch current in-client is the index's) */
  bannedAuthors: Set<string>;
  tombstoned: Set<string>;
  /** post_id hex → stored TombstoneRecordV2 (the armor; placeholder
   *  ruling 2026-10-27: the render draws FROM these records — reason +
   *  admin signature verified against params admin_vk, fail-closed). */
  tombstoneRecords: Map<string, RawTombstoneRecordClient>;
  /** target_post_id hex → QuoteAttestations (cross-thread backlinks,
   *  ADR 0035 D6 — the shard stores them; the client renders them) */
  backlinks: Map<string, RawQuoteAttestationClient[]>;
  /** post-vote tally (R2.7/R7): voter hex → target-key hex → record.
   *  The webUI counts raw tallies only (user scoping: the bayesian
   *  scoring is deferred — READ-ONLY math-free display). */
  votes: Map<string, Map<string, RawVoteRecordClient>>;
}

/** Client shape of one stored QuoteAttestation (raw byte-array fields
 *  exactly as CBOR decodes them; normalize with hex at the render site). */
export interface RawQuoteAttestationClient {
  source_post_id: ArrayLike<number>;
  source_thread_id: ArrayLike<number>;
  target_post_id: ArrayLike<number>;
  author: ArrayLike<number>;
  timestamp: number;
  signature: ArrayLike<number>;
}

/** Client shape of one stored VoteRecord (raw byte-array fields exactly
 *  as CBOR decodes them — VoteTarget is serde externally-tagged:
 *  { Post: bytes } | { Author: bytes }). */
export interface RawVoteRecordClient {
  voter: ArrayLike<number>;
  target: { Post: ArrayLike<number> } | { Author: ArrayLike<number> };
  approve: boolean;
  ts: number;
  signature: ArrayLike<number>;
}

/** Client shape of one stored TombstoneRecordV2 (the thread shard's
 *  armor; raw byte-array fields exactly as CBOR decodes them). */
export interface RawTombstoneRecordClient {
  post_id: ArrayLike<number>;
  timestamp: number;
  reason: string;
  signature: ArrayLike<number>;
}

/** Client shape of one fan-out TombstoneNotice (the index/tag/user-shard
 *  ledger copies; raw byte-array fields exactly as CBOR decodes them). */
export interface RawTombstoneNoticeClient {
  post_id: ArrayLike<number>;
  thread_id: ArrayLike<number>;
  reason: string;
  signature: ArrayLike<number>;
}

/** Decode one tombstoned ledger map: post hex → decoded notice copy.
 *  Placeholder ruling (2026-10-27): the client renders FROM these
 *  records, not just from the key set. */
function decodeTombstoneNotices(
  raw: Map<ArrayLike<number>, unknown> | undefined,
): Map<string, RawTombstoneNoticeClient> {
  const out = new Map<string, RawTombstoneNoticeClient>();
  for (const [k, v] of mapBy32(raw ?? new Map()) as Map<string, RawTombstoneNoticeClient>) {
    out.set(k, { ...v });
  }
  return out;
}

export function decodeThreadShardState(bytes: Uint8Array): ThreadShardClient {
  if (!bytes || bytes.length === 0) {
    // Born-empty hosting: no OP yet, no replies — the "hungry thread"
    // state the delivery-order design makes visible and retryable.
    return {
      op: null, opHex: "", replies: new Map(), closed: false,
      bannedAuthors: new Set(), tombstoned: new Set(),
      tombstoneRecords: new Map(),
      backlinks: new Map(), votes: new Map(),
    };
  }
  const raw = decodeObj(bytes) as {
    op?: RawPostV2 | null;
    replies?: Map<ArrayLike<number>, RawPostV2>;
    closed?: boolean;
    bans?: Map<ArrayLike<number>, unknown>;
    tombstones?: Map<ArrayLike<number>, unknown>;
    backlinks?: Map<ArrayLike<number>, RawQuoteAttestationClient[]>;
    votes?: Map<ArrayLike<number>, Map<ArrayLike<number>, RawVoteRecordClient>>;
  };
  const replies = new Map<string, PostV2Client>();
  for (const [k, v] of mapBy32(raw.replies ?? new Map()) as Map<string, RawPostV2>) {
    replies.set(k, toPostV2(v));
  }
  const op = raw.op ? toPostV2(raw.op) : null;
  // Cross-thread backlinks: target_post_id hex → attestation list. The
  // ts rides as a number via num() (i64 decode boundary — same lesson as
  // every other u64/i64 field: one uncoerced BigInt wedges the cascade).
  const backlinks = new Map<string, RawQuoteAttestationClient[]>();
  for (const [k, list] of mapBy32(raw.backlinks ?? new Map()) as Map<string, RawQuoteAttestationClient[]>) {
    backlinks.set(
      k,
      (list ?? []).map((a) => ({ ...a, timestamp: num(a.timestamp) })),
    );
  }
  // Post-vote tally (R2.7): voter hex → target-key hex → record. ts
  // rides through num() (i64 decode boundary — same lesson as every
  // other i64 field: one uncoerced BigInt wedges the cascade).
  const votes = new Map<string, Map<string, RawVoteRecordClient>>();
  for (const [voter, inner] of mapBy32(raw.votes ?? new Map()) as Map<string, Map<ArrayLike<number>, RawVoteRecordClient>>) {
    const dec = new Map<string, RawVoteRecordClient>();
    for (const [k, v] of mapBy32(inner ?? new Map()) as unknown as Map<string, RawVoteRecordClient>) {
      dec.set(k, { ...v, ts: num(v.ts) });
    }
    votes.set(voter, dec);
  }
  // Stored armor records (TombstoneRecordV2): ts rides num() like every
  // other i64 field; the placeholder render verifies the signature
  // against params admin_vk before drawing anything from a record.
  const tombstoneRecords = new Map<string, RawTombstoneRecordClient>();
  for (const [k, v] of mapBy32(raw.tombstones ?? new Map()) as Map<string, RawTombstoneRecordClient>) {
    tombstoneRecords.set(k, { ...v, timestamp: num(v.timestamp) });
  }
  return {
    op,
    opHex: op ? postV2Id(op) : "",
    replies,
    closed: raw.closed === true,
    bannedAuthors: new Set([...(raw.bans?.keys() ?? [])].map((k) => key32Hex(k))),
    tombstoned: new Set(tombstoneRecords.keys()),
    tombstoneRecords,
    backlinks,
    votes,
  };
}

/** Raw tally for ONE post (R7.3: the UI computes its own numbers).
 *  Counts the WINNING record per voter on that target — replays are
 *  already collapsed by the contract's dedup map. */
export function postVoteCounts(
  st: ThreadShardClient,
  postHex: string,
): { approve: number; disapprove: number } {
  let approve = 0;
  let disapprove = 0;
  // st.votes is absent on minimal/loading client shapes (older wire
  // states, bare fixtures) — votes default to zero there.
  for (const inner of (st.votes ?? new Map()).values()) {
    const rec = inner.get(postHex);
    if (rec) {
      const t = rec.target as { Post?: ArrayLike<number>; Author?: ArrayLike<number> };
      if (t.Post && key32Hex(t.Post) === postHex) {
        if (rec.approve) approve++;
        else disapprove++;
      }
    }
  }
  return { approve, disapprove };
}

/** Raw author tally for ONE subject (R6/R7: the UI computes its own
 *  numbers — the scoring on top stays deferred). Counts the WINNING
 *  record per voter whose target is THAT author: the contract's nested
 *  dedup map already collapsed replays to one record per (voter,
 *  target), and the target is re-checked here (postVoteCounts's same
 *  defence) so a record keyed under some other target can never leak
 *  into a profile's count. */
export function authorVoteCounts(
  votes: Map<string, Map<string, RawVoteRecordClient>> | undefined,
  authorHex: string,
): { approve: number; disapprove: number } {
  let approve = 0;
  let disapprove = 0;
  for (const inner of (votes ?? new Map()).values()) {
    for (const rec of inner.values()) {
      const t = rec.target as { Post?: ArrayLike<number>; Author?: ArrayLike<number> };
      if (t.Author && key32Hex(t.Author) === authorHex) {
        if (rec.approve) approve++;
        else disapprove++;
      }
    }
  }
  return { approve, disapprove };
}

/** post_id for a client-decoded PostV2 (wire.ts's derivation). */
export function postV2Id(p: PostV2Client): string {
  const body: SigningBodyV2 = {
    author: bytes32FromHex(p.body.authorHex),
    author_name: p.body.authorName,
    timestamp: p.body.timestamp,
    content: p.body.content,
    title: p.body.title,
    tags: p.body.tags,
    media: p.body.media
      ? {
          media_key: bytes32FromHex(p.body.media.mediaKeyHex),
          image_hash: bytes32FromHex(p.body.media.imageHashHex),
        }
      : null,
    post_refs: p.body.postRefPairs.map((r) => ({
      post_id: bytes32FromHex(r.post),
      thread_id: bytes32FromHex(r.thread),
    })),
  };
  const id = postIdFromSigningBytes(body);
  return [...id].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// ─── Pending-post decode (Q2 amendment: render pending items from the
// restored outbox). An outbox entry carries the thread-shard envelope
// bytes ([VER][TAG=1][CBOR {"Post": {...}}]); decode them back to the
// client shape so a pending OP/reply renders in the pending style before
// (or instead of) its shard state arriving.

export function decodePendingEnvelopePost(bytes: Uint8Array): PostV2Client | null {
  try {
    if (bytes.length < 3 || bytes[0] !== 1 /* ENVELOPE_VERSION */ || bytes[1] !== 1) return null;
    // {"Post": {...}} — serde externally-tagged one-key map
    const inner = objOf<Record<string, unknown>>(stateDecoder.decode(bytes.subarray(2)));
    const raw = (inner && typeof inner === "object" && "Post" in inner
      ? (inner as Record<string, unknown>)["Post"]
      : null) as RawPostV2 | null;
    if (!raw || typeof raw !== "object") return null;
    return toPostV2(raw);
  } catch (e) {
    console.warn("[freechan:v2] pending-post envelope decode:", e);
    return null;
  }
}
