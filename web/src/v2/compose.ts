// WP4 compose + fan-out outbox (ADR 0037 D3, 0036 D7's map).
//
// One user act → N deliveries, assembled client-side, each an
// independent signed record PUT to its contract instance. The outbox is
// the per-post delivery checklist: pending/confirmed per record, retry
// on reconnect, diagnostic log only in the UI (Q2's no-chrome rule —
// the UI shows ONE transient pending state, never per-delivery chrome).
//
// Delivery targets per 0036 D7:
//   OP (1..5 tags):            thread-shard ← Post (envelope, PUT new
//                              instance); index ← DeltaWrap{Register}
//                              + DeltaWrap{Notice}; user-shard ← bare
//                              Notice; each tag-shard ← DeltaWrap{Notice}
//   Reply:                     thread-shard ← Post (envelope, update);
//                              index ← DeltaWrap{Notice}; user-shard ←
//                              bare Notice; each of the thread's
//                              tag-shards ← DeltaWrap{Notice}
//   Claim name:                registry ← {"Claim": ClaimName}
//   Cross-thread quote (extra):target thread-shard ← QuoteAttestation

import { ed25519 } from "@noble/curves/ed25519.js";
import {
  envelopePost,
  wrapIndexDelta,
  bareNotice,
  postSigningBytes,
  noticeSigningBytes,
  registerSigningBytes,
  claimSigningBytes,
  quoteAttestationSigningBytes,
  voteSigningBytes,
  envelopeVote,
  type VoteRecord,
  type VoteTarget,
  type PostV2,
  type SigningBodyV2,
  type PostNotice,
  type RegisterThread,
  type ClaimName,
  type QuoteAttestation,
  type Bytes32,
  MAX_NOTICE_PREVIEW,
} from "./wire";
import type { V2Conn } from "./conn";

// ─── Skeletonkey credential (v1 type carried) ─────────────────────────

export interface SkeletonKeyCredential {
  body: string;
  signature_b64: string;
}

export interface SessionIdentity {
  /** 32-byte ed25519 seed (memory only) */
  seed: Uint8Array;
  /** verifying key = ed25519 pubkey */
  vk: Bytes32;
  /** the claimed name (must exist in the registry before posting) */
  displayName: string;
  credential: SkeletonKeyCredential;
}

// ─── Builders (the client-side of each signed record) ─────────────────

export function buildPost(
  session: SessionIdentity,
  input: {
    content: string;
    title?: string; // OPs only
    tags?: string[]; // OPs only
    media?: { media_key: Bytes32; image_hash: Bytes32 } | null;
    postRefs?: { post_id: Bytes32; thread_id: Bytes32 }[];
  },
): PostV2 {
  const body: SigningBodyV2 = {
    author: session.vk,
    author_name: session.displayName,
    // epoch SECONDS — every consumer (relativeTime, index lastActivity,
    // register/notice ts, the shard's keep-higher-ts merge law) expects
    // seconds; a ms stamp here made every post ~1.7e12 s in the future,
    // which relativeTime's d<60 branch (catching negatives) rendered as
    // a "just now" that no render, reload, or tick could ever move.
    timestamp: Math.floor(Date.now() / 1000),
    content: input.content,
    title: input.title ?? null, // OP
    tags: input.title ? (input.tags ?? []) : [], // replies carry no tags
    media: input.media ?? null,
    post_refs: input.postRefs ?? [],
  };
  const signature = ed25519.sign(postSigningBytes(body), session.seed);
  return {
    body,
    signature,
    credential: session.credential,
    author_name: session.displayName,
  };
}

export function buildNotice(
  session: SessionIdentity,
  threadId: Bytes32,
  postId: Bytes32,
  action: "Op" | "Reply",
  preview: string,
): PostNotice {
  const base = {
    thread_id: threadId,
    reply_post_id: postId,
    author: session.vk,
    ts: Math.floor(Date.now() / 1000), // epoch seconds (see buildPostV2)
    action,
    preview: preview.slice(0, MAX_NOTICE_PREVIEW),
  };
  return {
    ...base,
    signature: ed25519.sign(noticeSigningBytes(base), session.seed),
  };
}

export function buildRegister(
  session: SessionIdentity,
  threadId: Bytes32,
  body: SigningBodyV2,
): RegisterThread {
  const rt0 = {
    thread_id: threadId,
    title: body.title ?? "",
    tags: body.tags,
    excerpt: body.content.slice(0, 200),
    thumb: body.media ? body.media.media_key : null,
    thumb_hash: body.media ? body.media.image_hash : null,
    author: session.vk,
    ts: body.timestamp,
  };
  return {
    ...rt0,
    signature: ed25519.sign(registerSigningBytes(rt0), session.seed),
  };
}

export function buildClaim(session: SessionIdentity, name: string): ClaimName {
  const c0 = { author: session.vk, name, ts: Math.floor(Date.now() / 1000) }; // epoch seconds
  return {
    ...c0,
    signature: ed25519.sign(claimSigningBytes(c0), session.seed),
  };
}

/**
 * Cross-thread quote attestation (ADR 0035 D6). S in A (the reply being
 * published) quotes T in B (the foreign post). Signed under the
 * freechan:quote:v2: domain; delivered to B's thread-shard (NOT A's).
 */
export function buildQuoteAttestation(
  session: SessionIdentity,
  sourcePostId: Bytes32,
  sourceThreadId: Bytes32,
  targetPostId: Bytes32,
): QuoteAttestation {
  const q0 = {
    source_post_id: sourcePostId,
    source_thread_id: sourceThreadId,
    target_post_id: targetPostId,
    author: session.vk,
    timestamp: Math.floor(Date.now() / 1000), // epoch seconds
  };
  return {
    ...q0,
    signature: ed25519.sign(quoteAttestationSigningBytes(q0), session.seed),
  };
}

/**
 * Build one signed vote (R7.2). The caller picks the target: a post id
 * (its thread's shard receives it) or an author vk (that author's
 * user-shard receives it). ts is epoch-MILLISECONDS — the same i64-ms
 * field every other state record carries (vote changes are new events;
 * highest ts wins per (voter, target)).
 */
export function buildVote(
  session: SessionIdentity,
  target: VoteTarget,
  approve: boolean,
): VoteRecord {
  const v0 = {
    voter: session.vk,
    target,
    approve,
    ts: Date.now(),
  };
  return {
    ...v0,
    signature: ed25519.sign(voteSigningBytes(v0), session.seed),
    credential: session.credential,
  };
}

/**
 * Assemble the vote's delivery: ONE delta to ONE instance (R7's
 * per-shard addressing — no fan-out). Paced like any other delta by
 * sendDelta's per-instance SEND_PACE_MS (votes to the same shard pace
 * like any delta — t_cc9b1205).
 */
export function voteDelivery(
  record: VoteRecord,
  instanceB58: string,
): DeliveryTarget[] {
  return [
    {
      label: "vote",
      instanceB58,
      bytes: envelopeVote(record),
    },
  ];
}

// ─── The outbox (D3: per-post delivery checklist, retry on reconnect) ─

export interface DeliveryTarget {
  /** which contract instance this delivery goes to */
  instanceB58: string;
  /** encoded delta bytes */
  bytes: Uint8Array;
  /** human-readable label for diagnostics ("index", "tag:economics", …) */
  label: string;
}

export interface OutboxEntry {
  postId: string; // hex post_id this outbox entry is about
  /** hex thread id the entry's post belongs to (carried at trackOutbox
   *  time — submitOpV2/submitReplyV2 both know it). ONE-ID ruling: an OP
   *  entry could derive this from postId, but a REPLY entry cannot — its
   *  only wire trace is the `thread` delivery's instanceB58, and
   *  reverse-mapping that id drifts. The outbox-confirm self-heal
   *  (t_a5ad801e) reads it to name the shard to re-fetch. */
  threadIdHex?: string;
  /** author vk hex (64) an author-vote entry targets — the
   *  VoteTarget::Author leg's self-heal key (t_b7cda3e3): on that
   *  delivery's CONFIRM, main.ts re-drives THIS author's profile page so
   *  the header tally rises in place. Absent on post/vote/OP entries. */
  authorVkHex?: string;
  deliveries: {
    label: string;
    instanceB58: string; // target instance (base58)
    bytes: Uint8Array;
    /** pending = not yet attempted / awaiting a flush pass; queued =
     *  attempted but timed out against a still-instantiating target
     *  (B3 t_6866e5db: the cold-instantiate norm, retried by the
     *  re-flush — NOT a failure); confirmed = merged; failed = the
     *  target genuinely rejected it (manual retry affordance);
     *  abandoned = withheld because the entry's THREAD leg was refused
     *  (Q2 re-amendment, 2026-10-26): a notice for a post the thread
     *  shard does not hold is the permanent phantom feed entry — the
     *  legs carry the refusal in their reason and are never re-driven
     *  by the ticks (the loader keeps the verdict across a reload —
     *  t_9b865da8 — and the settled entry purges rather than re-send). */
    state: "pending" | "queued" | "confirmed" | "failed" | "abandoned";
    /** WHY the target refused it (t_76104c7c): the contract's own wording,
     *  read off the node's refusal frame (v2/refusal-frame.ts). Only set on
     *  `failed`; cleared when a later pass confirms. This is the difference
     *  between "delivery pending" and "the board will never take this post",
     *  which used to be indistinguishable at the client. */
    reason?: string;
  }[];
}

/**
 * Assemble one act's deliveries (0036 D7 + the Q2 re-amendment,
 * 2026-10-26: the THREAD leg goes FIRST and flushOutbox gates every
 * board-visible leg behind its confirm). The OP's flow:
 *   1. media contract PUT (caller does this first — image hosted before
 *      any post carries it)
 *   2. thread-shard: PUT new instance (envelope Post, empty initial
 *      state) — the caller's born-empty putIfMissing, before flush
 *   Outbox order (a refused OP leaves NOTHING behind it):
 *   3. thread-shard: envelope Post
 *   4. index: DeltaWrap{Register} with op_post evidence (legacy
 *      op_body_tags retired — ADR 0037 D1)
 *   5. index: DeltaWrap{Notice} (Op)
 *   6. user-shard: bare PostNotice
 *   7. each tag-shard: DeltaWrap{Register}, then DeltaWrap{Notice}
 * The claim-before-first-post ordering (D3's login gate) is the caller's
 * sequencing duty: claim confirms BEFORE the OP fan-out starts.
 */
export function assembleOpDeliveries(args: {
  post: PostV2;
  register: RegisterThread;
  notice: PostNotice;
  threadShardId: string;
  indexId: string;
  userShardId: string;
  tagShardIds: string[];
  /** Cross-thread quote attestations (ADR 0035 D6): pre-encoded envelopes
   *  + the target shard instance each goes to (t_350579d3 — the new-thread
   *  OP path carries the same split as replies: the OP's own post_ref
   *  block excludes foreign refs; each foreign ref becomes a signed
   *  QuoteAttestation delivered to the TARGET thread's shard). Empty for
   *  plain OPs. */
  attestations?: { instanceB58: string; bytes: Uint8Array }[];
}): DeliveryTarget[] {
  const out: DeliveryTarget[] = [];
  // ORDER RULE (ADR 0037 Q2 re-amendment, 2026-10-26): the THREAD body
  // goes FIRST, and flushOutbox gates every board-visible leg behind its
  // CONFIRM. The 2026-09-28 order (index first, body last) priced only
  // mid-fan-out interruptions, because a contract refusal was then
  // invisible — it arrived as a silent 30 s timeout. Refusal visibility
  // (t_76104c7c) re-priced the rule: the refusal class is the only leg
  // whose "no" leaves a permanent, reader-visible phantom — an index /
  // user-shard / tag entry for a post the thread shard does not hold —
  // while the interruption class the old order was designed for is what
  // the persisted outbox already heals. A refused thread leg therefore
  // abandons the legs behind it (flushOutbox's gate); the notices never
  // send past an unconfirmed body. Register still precedes its Notice
  // everywhere — that dependency (the designed reject-and-relay
  // avoidance, ADR 0037 Q2 side benefit) is untouched by this
  // re-amendment. Freenet has no multi-instance atomicity (one
  // UpdateRequest per message; each update_state commits under the
  // merge law), so ordering plus the confirm gate IS the
  // partial-failure strategy.
  // 1. thread-shard ← the OP itself (envelope Post). The instance-PUT is
  //    the caller's sequencing duty before flush (submitOpV2 PUTs
  //    born-empty first) — among the OUTBOX deliveries the body goes
  //    first, so a refused OP leaves nothing behind it.
  out.push({
    label: "thread",
    instanceB58: args.threadShardId,
    bytes: envelopePost(args.post),
  });
  // 2. index ← registration (op_post evidence; legacy path retired) —
  //    gated behind the thread confirm.
  out.push({
    label: "index",
    instanceB58: args.indexId,
    bytes: wrapIndexDelta({ Register: args.register }, args.post),
  });
  // 3. index ← PostNotice (activity record) — index_notice rejects
  //    notices for unregistered threads, so it rides behind the Register.
  out.push({
    label: "index-notice",
    instanceB58: args.indexId,
    bytes: wrapIndexDelta({ Notice: args.notice }),
  });
  // 4. user-shard ← bare notice (D1's asymmetry)
  out.push({
    label: "user-shard",
    instanceB58: args.userShardId,
    bytes: bareNotice(args.notice),
  });
  // 5. each tag-shard ← registration BEFORE its notice (D7's "PostNotice+
  //    descriptor" pairing — defs.rs tag mode admits the descriptor first;
  //    the tag-shard Write gate is thread-level: a bare notice arriving
  //    before the shard holds a descriptor is rejected-and-forgotten).
  //    Registration-first also removes the designed reject-and-relay pass
  //    for the first OP of a newly minted tag.
  for (const tagId of args.tagShardIds) {
    out.push({
      label: `tag-reg:${tagId.slice(0, 8)}`,
      instanceB58: tagId,
      bytes: wrapIndexDelta({ Register: args.register }, args.post),
    });
    out.push({
      label: `tag:${tagId.slice(0, 8)}`,
      instanceB58: tagId,
      bytes: wrapIndexDelta({ Notice: args.notice }),
    });
  }
  // Cross-thread quote attestations (ADR 0035 D6): one envelope per
  // TARGET shard, riding the SAME outbox entry as the OP that quotes —
  // the exact tail the reply path already appends (t_350579d3: the
  // new-thread compose path previously skipped this split entirely, so
  // an OP quoting another thread's post left that thread's shard with
  // no toast — a silent skip, not an error).
  // Order: after the thread delta (the OP lands in its own shard first;
  // the attestation is metadata about it — thread-leg-FIRST per the Q2
  // re-amendment, and D6 accepts a dangling backlink as metadata-only,
  // but normal ordering avoids it). The arg is a PRE-ENCODED envelope
  // (t_17c04a34: the caller runs wire.envelopeQuoteAttestation itself)
  // — pass through verbatim; a second wrap here produced a
  // double-tagged payload the contract's serde enum cannot parse.
  for (const att of args.attestations ?? []) {
    out.push({
      label: `quote:${att.instanceB58.slice(0, 8)}`,
      instanceB58: att.instanceB58,
      bytes: att.bytes,
    });
  }
  return out;
}

export function assembleReplyDeliveries(args: {
  post: PostV2;
  notice: PostNotice;
  threadShardId: string;
  indexId: string;
  userShardId: string;
  threadTagIds: string[];
  /** Cross-thread quote attestations (ADR 0035 D6): pre-encoded envelopes
   *  + the target shard instance each goes to. Empty for plain replies. */
  attestations?: { instanceB58: string; bytes: Uint8Array }[];
}): DeliveryTarget[] {
  // ORDER RULE (0037 Q2 re-amendment, 2026-10-26): the THREAD leg goes
  // FIRST — a refused reply must land NOTHING anywhere, because an
  // index / user-shard / tag notice for a post the thread shard refused
  // is a permanent, reader-visible phantom feed entry (t_b014a7c9). The
  // reply's other deliveries are independent merges and wait behind the
  // thread leg's CONFIRM (flushOutbox's gate); attestations stay after
  // the thread leg. (Supersedes the 09-28 board-visible-first order —
  // the full re-pricing sits on assembleOpDeliveries' ORDER RULE.)
  const out: DeliveryTarget[] = [
    {
      label: "thread",
      instanceB58: args.threadShardId,
      bytes: envelopePost(args.post),
    },
    {
      label: "index",
      instanceB58: args.indexId,
      bytes: wrapIndexDelta({ Notice: args.notice }),
    },
    {
      label: "user-shard",
      instanceB58: args.userShardId,
      bytes: bareNotice(args.notice),
    },
  ];
  for (const tagId of args.threadTagIds) {
    out.push({
      label: `tag:${tagId.slice(0, 8)}`,
      instanceB58: tagId,
      bytes: wrapIndexDelta({ Notice: args.notice }),
    });
  }
  // Cross-thread quote attestations (ADR 0035 D6): one envelope per
  // TARGET shard, riding the SAME outbox entry as the reply that quotes.
  // Order: after the thread delta (the source post lands in its own
  // shard first; a backlink whose source never lands is the dangling
  // case D6 accepts as metadata-only, but normal ordering avoids it).
  // The arg is a PRE-ENCODED envelope (t_17c04a34: submitReplyV2 runs
  // wire.envelopeQuoteAttestation itself) — pass through verbatim; a
  // second wrap here produced a double-tagged payload the contract's
  // serde enum cannot parse.
  for (const att of args.attestations ?? []) {
    out.push({
      label: `quote:${att.instanceB58.slice(0, 8)}`,
      instanceB58: att.instanceB58,
      bytes: att.bytes,
    });
  }
  return out;
}

/**
 * Flush the outbox: send every pending delivery in order (the WS layer
 * serializes anyway), marking each confirmed on resolve. Returns the
 * number still pending. No remote-round-trip waits: failures stay
 * pending for the reconnect retry (D3's liveness model).
 *
 * B3 finding 2 (run 174611, probe t_9285c8be / t_ad1b9956): every send
 * is raced against SEND_CAP_MS — the stdlib's own request timeout is a
 * hard-coded 30 s, and a COLD-INSTANTIATE delivery (first OP's
 * thread-shard delta) resolves server-side long after it, so an
 * uncapped pass can never win while it pends (measured: 90.2 s flush,
 * 3×30 s all on the cold thread delta; every other delivery sub-50 ms).
 * The cap RACES the call, it does not cancel it: the chain op runs to
 * its natural completion (the same-key write rule stays intact — the
 * slot is never leaked), the flush just stops waiting. In-flight sends
 * are tracked per delivery (inFlightSends) so a later pass or re-flush
 * never stacks a SECOND op for the same instance on the write chain —
 * it skips until the outstanding op settles (timeout or answer).
 *
 * Q2 re-amendment (2026-10-26): the flush is GATED on the entry's
 * `thread` leg — see the CONFIRM GATE comment in the body.
 */
export const SEND_CAP_MS = 5_000;

/** Deliveries with an outstanding (uncancellable) sendDelta on the wire.
 *  Keyed by the delivery OBJECT (identity-stable in the outbox map
 *  across passes and re-flushes; fresh objects after a restore). */
const inFlightSends = new WeakSet<object>();

/** Race one delivery's send against SEND_CAP_MS. Skips (resolves
 *  false) without touching the wire when a previous send for the same
 *  delivery is still outstanding. Resolves true iff this call's send
 *  CONFIRMED (the cap rejecting counts as not-confirmed). */
async function cappedSend(conn: V2Conn, d: OutboxEntry["deliveries"][number]): Promise<boolean> {
  if (inFlightSends.has(d)) return false; // outstanding op owns the verdict
  inFlightSends.add(d);
  let settled = false;
  return new Promise<boolean>((resolve, reject) => {
    const done = (ok: boolean) => {
      if (!settled) {
        settled = true;
        resolve(ok);
      }
    };
    const timer = setTimeout(() => done(false), SEND_CAP_MS);
    conn
      .sendDelta(d.instanceB58, d.bytes)
      .then(
        () => {
          clearTimeout(timer);
          // release the in-flight marker when the OP settles, not when
          // the cap fires — until this line a re-flush tick sees the
          // delivery as owned and skips instead of stacking a second op
          inFlightSends.delete(d);
          done(true);
        },
        (e: unknown) => {
          clearTimeout(timer);
          inFlightSends.delete(d);
          if (!settled) {
            settled = true;
            reject(e);
          }
        },
      );
  });
}

export async function flushOutbox(
  conn: V2Conn,
  entry: OutboxEntry,
  onProgress?: (done: number, total: number) => void,
): Promise<{ confirmed: number; failed: number }> {
  let confirmed = 0;
  let failed = 0;
  // CONFIRM GATE (ADR 0037 Q2 re-amendment, 2026-10-26): the board-visible
  // legs of a post entry send only AFTER the entry's `thread` leg
  // CONFIRMS. A REFUSED thread leg is terminal (the contract rejected
  // these exact bytes and said why): the legs behind it are marked
  // `abandoned` with the refusal named in their reason and are never
  // sent by later passes — sending them would create index /
  // user-shard / tag entries for a post the thread shard does not hold
  // (the permanent phantom feed entry, t_b014a7c9). A TIMEOUT or
  // transport failure keeps them queued behind (no send this pass): a
  // timeout is indistinguishable from a pending refusal, and sending
  // past one would re-open the phantom on the next pass. Interruption
  // healing is unchanged: a thread leg already confirmed (earlier pass,
  // or restored from the persisted outbox after a crash) leaves the
  // gate open, and the remaining legs re-drive from there.
  // Resurrection: legs abandoned by an earlier pass or flush re-join as
  // pending the moment the gate OPENS — they were withheld only for
  // that confirm, and landing them behind a confirmed post cannot
  // re-open the phantom.
  const threadLeg = entry.deliveries.find((d) => d.label === "thread");
  if (threadLeg?.state === "confirmed") {
    for (const d of entry.deliveries) {
      if (d.state === "abandoned") {
        d.state = "pending";
        delete d.reason;
      }
    }
  }
  // Re-relay passes: tag-shard/index notice deliveries can legitimately
  // arrive before the registration they presuppose is visible to that
  // instance ("notice before registration; re-relay") — the contract
  // rejects-and-forgets, the client retries (0036 D7's liveness model).
  // A pass with NO state change and NO errors left means wedged; stop.
  // B3 finding 2: all passes are short-capped — a pass that pends past
  // SEND_CAP_MS leaves the delivery pending for the re-flush tick
  // (young entries: 2 s cadence) instead of eating a 30 s stdlib
  // timeout, and the in-flight skip keeps at most ONE outstanding op
  // per delivery on the write chain.
  // Entries without a `thread` leg (votes) have no gate: they behave
  // exactly as before.
  for (let pass = 0; pass < 3; pass++) {
    const pending = entry.deliveries.filter(
      (d) => d.state !== "confirmed" && d.state !== "abandoned",
    );
    if (pending.length === 0) break;
    // Gate order inside a pass: the thread leg attempts FIRST whatever
    // its array position (an entry restored from pre-amendment
    // persistence carries the old index-first order); while it is not
    // confirmed, the gate below holds every other delivery of the
    // entry back.
    pending.sort((a, b) => (a === threadLeg ? -1 : b === threadLeg ? 1 : 0));
    const stillFailed: typeof pending = [];
    let gateShut = false; // thread leg unconfirmed — nothing behind it sends this pass
    let refused = false; // thread leg REFUSED — abandon the legs behind it
    for (const d of pending) {
      if (threadLeg && threadLeg.state !== "confirmed" && d !== threadLeg) {
        stillFailed.push(d); // gated: keeps its state, untouched, unsent
        continue;
      }
      try {
        const sent = await cappedSend(conn, d);
        if (sent) {
          d.state = "confirmed";
          delete d.reason; // a recovered delivery carries no stale refusal
          confirmed++;
          if (d === threadLeg) {
            // the gate just opened: legs abandoned by an earlier pass or
            // flush re-join this fan-out (see resurrection above).
            for (const s of entry.deliveries) {
              if (s.state === "abandoned") {
                s.state = "pending";
                delete s.reason;
                pending.push(s);
              }
            }
          }
        } else {
          // cap fired (or an earlier op for this delivery is still
          // outstanding): stays pending — the re-flush tick re-drives.
          d.state = "pending";
          failed++;
          stillFailed.push(d);
          if (d === threadLeg) gateShut = true;
        }
      } catch (e) {
        // B3 (t_6866e5db, fix candidate b): the stdlib's 30 s "Request
        // timeout" is the COLD-INSTANTIATE norm (conn.ts classifyTimeout —
        // the PUT lands server-side minutes after this client-side
        // reject), NOT a hard failure. Marking it "failed" would put the
        // ⚠ retry chrome on a delivery that is merely QUEUED behind an
        // instance the node does not hold yet. "queued" renders the
        // honest delivering-dot state; only genuine errors earn "failed".
        //
        // t_76104c7c: a contract REFUSAL now arrives as its own error —
        // the node's refusal frame read by conn.ts's frame watcher — so it
        // lands in the else branch with the contract's wording attached,
        // instead of masquerading as "queued" for the next 24 h.
        if (e instanceof Error && e.message === "Request timeout") {
          d.state = "queued";
        } else {
          d.state = "failed";
          d.reason = (e instanceof Error ? e.message : String(e)).slice(0, 400);
          console.warn("[freechan] delivery REFUSED:", d.label, d.reason);
        }
        failed++;
        stillFailed.push(d);
        if (d === threadLeg) {
          gateShut = true;
          refused = threadLeg.state === "failed";
        }
      }
      onProgress?.(confirmed + failed, entry.deliveries.length);
      if (gateShut) break;
    }
    if (refused) {
      // Abandon every leg the gate was holding back, naming the refusal.
      // Terminal for this flush — and the periodic ticks will not
      // re-drive the entry either (reDrivable treats abandoned like
      // failed), so the withheld legs can never silently re-open the
      // phantom. The loader keeps the verdicts across a reload
      // (t_9b865da8) and the settled entry purges at load — the withheld
      // legs never send.
      const why = threadLeg?.reason ?? "thread leg refused";
      for (const s of entry.deliveries) {
        if (s === threadLeg || s.state === "confirmed" || s.state === "failed") continue;
        s.state = "abandoned";
        s.reason = `withheld — thread delivery refused: ${why}`.slice(0, 400);
      }
      break;
    }
    // A REFUSED side delivery is done arguing (t_76104c7c): the contract rejected
    // these exact bytes and said why, so another pass in this same flush can
    // only reproduce the same refusal. Queued/pending legs keep re-relaying
    // (the notice-after-registration liveness model above); legs the gate
    // held back this pass keep their state and rejoin the next pass's list.
    const next = stillFailed.filter((d) => d.state !== "failed" && d.state !== "abandoned");
    if (next.length === 0) break;
    if (pass < 2 && next.every((d) => inFlightSends.has(d))) {
      // every remaining delivery has an op already outstanding — a
      // further pass can only skip; stop the flush here.
      break;
    }
  }
  return { confirmed, failed };
}
