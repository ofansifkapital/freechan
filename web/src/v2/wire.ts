// WP4 client wire layer (ADR 0037 D1) — TypeScript mirrors of the Rust
// wire structs in common/src/v2/, with CBOR layout exactly matching the
// contracts' ciborium decoding.
//
// Encoding discipline (why each rule matters — the contracts reject
// malformed deltas fail-closed, so every classmate must round-trip):
//  - Field ORDER is the Rust declaration order — cbor-x encodes object
//    properties in insertion order, so each mirror object below lists
//    fields top-to-bottom in the same order as the Rust struct.
//  - Rust enums are serde externally-tagged: `NoticeAction::Op` ↔ "Op";
//    `DeltaPayload::Post(x)` ↔ { "Post": x }.
//  - `[u8; 32]` fields ↔ Uint8Array (CBOR byte string) — ciborium reads
//    fixed arrays as byte strings via serde.
//  - `Signature` ↔ plain 64-byte Uint8Array (serde_sig::serialize writes
//    sig.to_bytes() — a byte string, not a wrapped record).
//  - `Option<T>` ↔ null when None (cbor-x null; ciborium reads
//    serde-skip-none fields the same way). Fields with #[serde(default)]
//    are omitted on the Rust side when None — but ciborium's
//    deserialization treats an ABSENT field as default, so the client
//    omits None-valued defaultable fields entirely (never writes
//    explicit null for those) to stay byte-identical with the WP3
//    live-drive tool.
//  - Canonical signing bytes are MANUAL (not CBOR) — mirrors of the
//    Rust `signing_bytes()` impls, below.

import { blake3 } from "@noble/hashes/blake3.js";
import { encode as cborEncodeRaw, decode as cborDecode } from "cbor-x";
import bs58 from "bs58";

/**
 * CBOR encode for DELTAS going to the contracts.
 *
 * cbor-x encodes any number outside the 32-bit int range as CBOR float64
 * (0xfb) — but the contracts' serde/ciborium types are i64 (timestamp etc.)
 * and reject floats ("invalid type: floating point, expected integer").
 * Every delta UPDATE hung 30 s on exactly that, with the error swallowed
 * before it reached the client (STATUS-wp4 delivery blocker, root cause).
 *
 * Fix: cbor-x DOES emit integer CBOR for bigint values (0x1b u64 / 0x3b
 * neg-u64), which ciborium reads directly into i64. So before encoding,
 * every number that IS a mathematical integer and doesn't fit the u32
 * direct path is converted to bigint. Floats (none in our wire types but
 * defensively) and the low ints pass through untouched.
 *
 * Scope: DELTA ENCODING ONLY. State DECODE keeps plain cborDecode — the
 * integer fields there arrive as f64 from ciborium's serde i64 and must
 * STAY numbers (bigint would break the mapsAsObjects state decoding).
 * The states.ts decoders accept number-typed timestamps from both.
 */
function toCborBigints(v: unknown): unknown {
  if (typeof v === "number") {
    if (!Number.isInteger(v)) return v; // true floats: leave cbor-x alone
    if (v > 0xffffffff || v < -0x80000000) return BigInt(v);
    return v;
  }
  if (Array.isArray(v)) return v.map(toCborBigints);
  if (v instanceof Uint8Array) return v;
  if (v !== null && typeof v === "object") {
    const out: Record<string, unknown> = {};
    for (const [k, val] of Object.entries(v as Record<string, unknown>)) {
      out[k] = toCborBigints(val);
    }
    return out;
  }
  return v;
}

export function cborEncode(v: unknown): Uint8Array {
  return new Uint8Array(cborEncodeRaw(toCborBigints(v)));
}

// ─── Domains (mirrors of Rust consts — do not edit independently) ─────
export const POST_DOMAIN = "freechan:post:v2:";
export const REGISTER_THREAD_DOMAIN = "freechan:register-thread:v1:";
export const POST_NOTICE_DOMAIN = "freechan:post-notice:v1:";
export const CLAIM_NAME_DOMAIN = "freechan:claimname:v1:";

/** 32-byte id/key/hash. Enforce at construction sites (assertBytes32). */
export type Bytes32 = Uint8Array;

export function assertBytes32(b: Uint8Array, label: string): void {
  if (b.length !== 32) throw new Error(`${label} must be 32 bytes, got ${b.length}`);
}

// ─── Caps (mirrors of common/v2/post.rs consts) ───────────────────────
export const MAX_POST_TEXT = 16 * 1024;
export const MAX_TITLE_V2 = 256;
// NOTE: ADR 0025's settled value carried into v2 is 5 per OP; the
// post.rs MAX_TAGS_V2=8 is the structural ceiling, the index's
// index_register enforces ≤5 (MAX_TAGS). The composer caps at 5.
export const MAX_TAGS = 5;
export const MAX_NOTICE_PREVIEW = 256;
/** Reply quote-ref cap (ADR 0035 D6) — the Rust contract's MAX_POST_REFS. */
export const MAX_POST_REFS = 10;

// ─── v2 Post wire types (mirrors of common/src/v2/post.rs) ────────────

export interface PostRef {
  post_id: Bytes32;
  thread_id: Bytes32;
}

export interface MediaCommitments {
  media_key: Bytes32;
  image_hash: Bytes32;
}

export interface SigningBodyV2 {
  author: Bytes32;
  author_name?: string | null;
  timestamp: number; // i64 LE in signing bytes
  content: string;
  title?: string | null; // OPs only
  tags: string[]; // replies: empty
  media?: MediaCommitments | null;
  post_refs: PostRef[]; // replies only; OPs: empty
}

export interface PostV2 {
  body: SigningBodyV2;
  /** field `signature` — 64-byte raw ed25519 (byte string on wire) */
  signature: Uint8Array;
  /** The skeletonkey credential (v1 type reused unchanged) */
  credential: unknown;
  /** mirror of body.author_name, checked for equality by the shard */
  author_name?: string | null;
}

// ─── Notice types (mirrors of common/src/v2/notices.rs) ───────────────

export type NoticeAction = "Op" | "Reply";

export interface PostNotice {
  thread_id: Bytes32;
  reply_post_id: Bytes32;
  author: Bytes32;
  ts: number;
  action: NoticeAction;
  preview: string;
  /** field `signature` — 64-byte raw ed25519 */
  signature: Uint8Array;
}

export interface RegisterThread {
  thread_id: Bytes32;
  title: string;
  tags: string[];
  excerpt: string;
  thumb: Bytes32 | null;
  /** BLAKE3(image bytes) for the OP's media — integrity commitment carried
   *  with thumb so list surfaces verify fail-closed without a shard GET. */
  thumb_hash: Bytes32 | null;
  author: Bytes32;
  ts: number;
  /** field `signature` — 64-byte raw ed25519 */
  signature: Uint8Array;
}

// Name-registry (mirrors of contracts/freechan-name-registry/src/lib.rs)
export interface ClaimName {
  author: Bytes32;
  name: string;
  ts: number;
  /** field `signature` — 64-byte raw ed25519 */
  signature: Uint8Array;
}
export interface RegistryDelta {
  Claim?: ClaimName;
}

// ─── Canonical signing bytes (manual, mirrors of the Rust impls) ──────

function pushLenBlock(b: number[], bytes: Uint8Array | string): void {
  const u8 = typeof bytes === "string" ? utf8(bytes) : bytes;
  const len = u8.length;
  pushU32LE(b, len);
  for (let i = 0; i < len; i++) b.push(u8[i]);
}

/** present-flag u8 + u32 len LE + bytes (used for name/title blocks). */
function pushOptBlock(b: number[], s: string | null | undefined): void {
  if (s == null) {
    b.push(0);
    return;
  }
  b.push(1);
  pushLenBlock(b, s);
}

function pushTagsBlock(b: number[], tags: string[]): void {
  b.push(tags.length);
  for (const t of tags) pushLenBlock(b, t);
}

function pushU32LE(b: number[], v: number): void {
  b.push(v & 0xff, (v >>> 8) & 0xff, (v >>> 16) & 0xff, (v >>> 24) & 0xff);
}

function pushI64LE(b: number[], v: number | bigint): void {
  // i64 as two u32 LE halves (timestamps fit in i53; sign-safe).
  // BigInt-safe: state decode now carries timestamps through as bigint
  // when ciborium's i64 → cbor-x maps big ints (recursion keeps them).
  const n = typeof v === "bigint" ? Number(v) : v;
  const lo = n % 0x1_0000_0000;
  const hi = Math.floor(n / 0x1_0000_0000);
  pushU32LE(b, lo >>> 0);
  pushU32LE(b, hi >>> 0);
}

export function bytes32FromHex(hex: string): Bytes32 {
  const b = new Uint8Array(32);
  for (let i = 0; i < 32; i++) b[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return b;
}

export function utf8(s: string): Uint8Array {
  return new TextEncoder().encode(s);
}

/** Mirror of SigningBodyV2::signing_bytes() — ADR 0035 D3 9-block layout. */
export function postSigningBytes(body: SigningBodyV2): Uint8Array {
  const b: number[] = [];
  for (const c of utf8(POST_DOMAIN)) b.push(c);
  assertBytes32(body.author, "author");
  for (let i = 0; i < 32; i++) b.push(body.author[i]);
  pushOptBlock(b, body.author_name);
  pushI64LE(b, body.timestamp);
  pushLenBlock(b, body.content);
  pushOptBlock(b, body.title);
  pushTagsBlock(b, body.tags);
  if (body.media) {
    b.push(1);
    assertBytes32(body.media.media_key, "media_key");
    assertBytes32(body.media.image_hash, "image_hash");
    for (let i = 0; i < 32; i++) b.push(body.media.media_key[i]);
    for (let i = 0; i < 32; i++) b.push(body.media.image_hash[i]);
  } else {
    b.push(0);
  }
  b.push(Math.min(body.post_refs.length, 10));
  for (const r of body.post_refs.slice(0, 10)) {
    assertBytes32(r.post_id, "post_ref.post_id");
    assertBytes32(r.thread_id, "post_ref.thread_id");
    for (let i = 0; i < 32; i++) b.push(r.post_id[i]);
    for (let i = 0; i < 32; i++) b.push(r.thread_id[i]);
  }
  return new Uint8Array(b);
}

export function postIdFromSigningBytes(body: SigningBodyV2): Bytes32 {
  return blake3(postSigningBytes(body));
}

/** thread_id = post_id = BLAKE3(POST_DOMAIN ‖ OP signing bytes) (0035 D3, one id). */
export function threadIdFromOp(body: SigningBodyV2): Bytes32 {
  return postIdFromSigningBytes(body);
}

/** Mirror of PostNotice::signing_bytes(). */
export function noticeSigningBytes(n: Omit<PostNotice, "signature">): Uint8Array {
  const b: number[] = [];
  for (const c of utf8(POST_NOTICE_DOMAIN)) b.push(c);
  assertBytes32(n.thread_id, "thread_id");
  assertBytes32(n.reply_post_id, "reply_post_id");
  assertBytes32(n.author, "notice author");
  for (let i = 0; i < 32; i++) b.push(n.thread_id[i]);
  for (let i = 0; i < 32; i++) b.push(n.reply_post_id[i]);
  for (let i = 0; i < 32; i++) b.push(n.author[i]);
  pushI64LE(b, n.ts);
  for (const c of utf8(n.action === "Op" ? "O" : "R")) b.push(c);
  // preview: RAW bytes, NO length prefix (the Rust impl appends directly)
  for (const c of utf8(n.preview)) b.push(c);
  return new Uint8Array(b);
}

/** Mirror of RegisterThread::signing_bytes(). */
export function registerSigningBytes(
  rt: Omit<RegisterThread, "signature">,
): Uint8Array {
  const b: number[] = [];
  for (const c of utf8(REGISTER_THREAD_DOMAIN)) b.push(c);
  assertBytes32(rt.thread_id, "thread_id");
  for (let i = 0; i < 32; i++) b.push(rt.thread_id[i]);
  for (const c of utf8(rt.title)) b.push(c);
  for (const t of rt.tags) {
    for (const c of utf8(t)) b.push(c);
    b.push(0); // NUL separator, exactly as the Rust impl
  }
  for (const c of utf8(rt.excerpt)) b.push(c);
  if (rt.thumb) {
    b.push(1);
    assertBytes32(rt.thumb, "thumb");
    for (let i = 0; i < 32; i++) b.push(rt.thumb[i]);
    // thumb_hash rides ONLY when thumb does; same optional-present flag +
    // bytes shape — byte-identical to the Rust canonical layout (notices.rs
    // RegisterThread::signing_bytes; test machine seal 2026-10-02).
    if (rt.thumb_hash) {
      b.push(1);
      assertBytes32(rt.thumb_hash, "thumb_hash");
      for (let i = 0; i < 32; i++) b.push(rt.thumb_hash[i]);
    } else {
      b.push(0);
    }
  } else {
    b.push(0);
  }
  assertBytes32(rt.author, "registration author");
  for (let i = 0; i < 32; i++) b.push(rt.author[i]);
  pushI64LE(b, rt.ts);
  return new Uint8Array(b);
}

/** Mirror of the registry's ClaimName canonical body. */
export function claimSigningBytes(
  c: Omit<ClaimName, "signature">,
): Uint8Array {
  const b: number[] = [];
  for (const ch of utf8(CLAIM_NAME_DOMAIN)) b.push(ch);
  assertBytes32(c.author, "claim author");
  for (let i = 0; i < 32; i++) b.push(c.author[i]);
  for (const ch of utf8(c.name)) b.push(ch);
  pushI64LE(b, c.ts);
  return new Uint8Array(b);
}

// ─── QuoteAttestation (mirror of envelope.rs QuoteAttestation) ─────────

/** "My post S quotes your post T" (ADR 0035 D6) — sent to the TARGET
 *  thread's shard when a reply in thread A quotes a post in thread B.
 *  Field order IS the wire order (cbor-x insertion-order discipline). */
export interface QuoteAttestation {
  source_post_id: Bytes32;
  source_thread_id: Bytes32;
  target_post_id: Bytes32;
  author: Bytes32;
  timestamp: number; // i64 LE in signing bytes — Rust field name IS the wire key
  signature: Uint8Array; // 64-byte raw ed25519
}

export const QUOTE_DOMAIN = "freechan:quote:v2:";

/** Mirror of QuoteAttestation::signing_bytes(): domain ‖ source_post ‖
 *  source_thread ‖ target_post ‖ author ‖ ts (i64 LE). */
export function quoteAttestationSigningBytes(
  q: Omit<QuoteAttestation, "signature">,
): Uint8Array {
  const b: number[] = [];
  for (const c of utf8(QUOTE_DOMAIN)) b.push(c);
  assertBytes32(q.source_post_id, "quote source_post_id");
  assertBytes32(q.source_thread_id, "quote source_thread_id");
  assertBytes32(q.target_post_id, "quote target_post_id");
  assertBytes32(q.author, "quote author");
  for (let i = 0; i < 32; i++) b.push(q.source_post_id[i]);
  for (let i = 0; i < 32; i++) b.push(q.source_thread_id[i]);
  for (let i = 0; i < 32; i++) b.push(q.target_post_id[i]);
  for (let i = 0; i < 32; i++) b.push(q.author[i]);
  pushI64LE(b, q.timestamp);
  return new Uint8Array(b);
}


// ─── Vote types (mirrors of common/src/v2/vote.rs — R7) ───────────────

export const VOTE_DOMAIN = "freechan:vote:v2:";

/** VoteTarget (R7.1): Post lands in the owning thread-shard, Author
 *  lands in the author's user-shard. */
export type VoteTarget = { Post: Bytes32 } | { Author: Bytes32 };

/** VoteRecord (R7.2): one signed vote — one per voter per target. */
export interface VoteRecord {
  voter: Bytes32;
  target: VoteTarget;
  approve: boolean;
  ts: number; // ms epoch, matches every other i64 ts field
  signature: Uint8Array; // 64-byte raw ed25519
  credential: unknown; // SkeletonKeyCredential (R1 admission model)
}

/** Mirror of VoteRecord::signing_bytes(): domain ‖ voter ‖ target-tag u8
 *  (0 = Post, 1 = Author) ‖ target-key ‖ approve u8 ‖ ts i64 LE. */
export function voteSigningBytes(
  v: Omit<VoteRecord, "signature" | "credential">,
): Uint8Array {
  const b: number[] = [];
  for (const c of utf8(VOTE_DOMAIN)) b.push(c);
  assertBytes32(v.voter, "vote voter");
  const [variant, key] = "Post" in v.target ? ["Post", v.target.Post] : ["Author", v.target.Author];
  for (let i = 0; i < 32; i++) b.push(v.voter[i]);
  b.push(variant === "Post" ? 0 : 1);
  assertBytes32(key, "vote target key");
  for (let i = 0; i < 32; i++) b.push(key[i]);
  b.push(v.approve ? 1 : 0);
  pushI64LE(b, v.ts);
  return new Uint8Array(b);
}

/** Vote envelope → the target shard (thread-shard for Post, user-shard
 *  for Author). Tag 9 — the reserved slot (contracts-and-deltas.md). */
export function envelopeVote(v: VoteRecord): Uint8Array {
  return envelope(TAG.VOTE, v, "Vote");
}

// ─── Envelope + DeltaWrap (mirrors of envelope.rs / defs.rs) ──────────

export const ENVELOPE_VERSION = 1;
export const TAG = {
  POST: 1,
  QUOTE_ATTESTATION: 2,
  TOMBSTONE: 3,
  BAN: 4,
  CLOSE_THREAD: 5,
  REGISTER_THREAD: 6,
  POST_NOTICE: 7,
  VOTE: 9,
} as const;

/**
 * The thread-shard update payload: [ENVELOPE_VERSION][tag][CBOR payload].
 * The client only ever constructs Post and QuoteAttestation variants;
 * the others are admin-side.
 */
export function envelopePost(post: PostV2): Uint8Array {
  return envelope(TAG.POST, post, "Post");
}
export function envelopeQuoteAttestation(qa: unknown): Uint8Array {
  return envelope(TAG.QUOTE_ATTESTATION, qa, "QuoteAttestation");
}
function envelope(tag: number, payload: unknown, variant: string): Uint8Array {
  // serde enum CBOR = externally tagged one-key map: {"Post": {...}}
  const body = cborEncode({ [variant]: payload });
  const out = new Uint8Array(2 + body.length);
  out[0] = ENVELOPE_VERSION;
  out[1] = tag;
  out.set(body, 2);
  return out;
}

/**
 * Index/tag-shard target wrap (mirror of defs.rs DeltaWrap):
 * `ModeDelta` is externally tagged, e.g. {"Register": rt}.
 * op_post is ALWAYS present going forward (legacy op_body_tags retired,
 * ADR 0037 D1): `op_body_tags` stays ABSENT (serde default), op_post
 * carries the signed OP.
 */
export interface DeltaWrap {
  delta:
    | { Register: RegisterThread }
    | { Notice: PostNotice }
    | { AddTag: unknown }
    | { RemoveTag: unknown }
    // Admin tombstone fan-out marker (t_92b0c37c): serde plain-derive
    // TombstoneNotice — post_id/thread_id/signature ride as CBOR int
    // arrays, the reason as text.
    | { TombstoneNotice: unknown };
  op_body_tags?: null; // retired — never written
  op_post?: PostV2; // present for Register / Notice
}

export function wrapIndexDelta(
  delta: DeltaWrap["delta"],
  op_post?: PostV2,
): Uint8Array {
  const w: Record<string, unknown> = { delta };
  if (op_post) w.op_post = op_post;
  return cborEncode(w);
}

/** Bare notice (user-shard target — ADR 0037 D1's asymmetry). */
export function bareNotice(n: PostNotice): Uint8Array {
  return cborEncode(n);
}

/** Registry claim: {"Claim": claim} on the wire. */
export function wrapClaim(c: ClaimName): Uint8Array {
  return cborEncode({ Claim: c });
}

// ─── Key derivation (freenet-stdlib 0.10.0 generate_id mirror) ────────
// instance_id = BLAKE3( CodeHash::from_code(wasm) || params_bytes )
// CodeHash::from_code = BLAKE3(wasm). The client embeds each contract's
// code hash (base58 text, committed at build time) — NOT the wasm bytes
// (multi-MB); the hash pins the code and is all the formula needs.

function b58decode(s: string): Uint8Array {
  const out = bs58.decode(s);
  if (out.length !== 32) throw new Error(`bad code hash b58: ${s}`);
  return out;
}

export function instanceId(codeHashB58: string, paramsBytes: Uint8Array): Bytes32 {
  const ch = b58decode(codeHashB58);
  const buf = new Uint8Array(32 + paramsBytes.length);
  buf.set(ch, 0);
  buf.set(paramsBytes, 32);
  return blake3(buf);
}

export function b58encode(b: Uint8Array): string {
  return bs58.encode(b);
}

// ─── CBOR round-trip helpers for contract STATES the client reads ─────

export function decodeState<T>(bytes: Uint8Array): T {
  return cborDecode(bytes) as T;
}
