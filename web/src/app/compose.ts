/**
 * Compose + reply submission — the UI/handler half of `main.ts`'s form
 * machinery (card 4/6 of the main.ts split).
 *
 * Extracted from `main.ts` as a PURE MOVE: same function bodies, same
 * strings, same order of side effects. The only edits are the module
 * boundary itself — re-renders go through `appHooks.render()`, the router
 * stays in the shell (so the reply handler takes its route as a parameter),
 * and the compose drafts live in `app/state.ts` because the shell's input
 * listeners still write them. An extracted module must never import
 * `main.ts`: dependency direction is `app/*` -> `v2/*`.
 *
 * This is the UI half only. The `v2/compose.ts` half — the signed-record
 * builders (`buildPost`, `buildNotice`, `buildRegister`,
 * `buildQuoteAttestation`) and the delivery assembly/outbox — is imported,
 * never duplicated: the two modules split *what gets signed* from *what the
 * form does*.
 *
 * Kept by the shell (`main.ts`, cards 5/6): `render`, `init`,
 * `attachEventListeners`, the router and the render shell. `main.ts` imports
 * the gates (`gateThreadPostButton` / `gateReplyButton` — also published to
 * `appHooks` for `app/media.ts`), the draft re-appliers that run after every
 * `render()`, the reply claim hint, `onTagAddClick` / `onNewThreadClick` /
 * `onReplyClick` for the event wiring, and `v2IndexStateRef` (still read by
 * the home and new-thread renderers).
 */
import { blake3 } from "@noble/hashes/blake3.js";
import bs58 from "bs58";
import { imageTooLargeMessage } from "../media";
import {
  bootstrap,
  connV2,
  trackOutbox,
  runtimeIndexState,
  isV2Connected,
  pageData,
  v2conn,
  boardBanWhy,
  boardBanListLoading,
} from "../v2/runtime";
import {
  fetchUserShardWasm,
  userShardParamsBytes,
  fetchIndexWasm,
  indexTagParamsBytes,
} from "../v2/conn";
import { MAX_POST_REFS, type Bytes32 } from "../v2/wire";
import { bytesFromHex64, escapeHtml } from "./dom";
import { appHooks, data, drafts, pendingImageFeedback, pendingImageFiles, session, ui } from "./state";
import { v2Session, hasClaimV2, waitingForRegistry, fileClaimV2 } from "./identity";
import { resolvePostRef } from "./route";
import { uploadMediaContract, clearSelectedImage } from "./media";

/** The slice of the shell's `Route` union the reply handler reads. The
 *  router itself stays in `main.ts` (cards 5/6), so the route arrives as a
 *  parameter instead of a `parseRoute()` call across the module boundary. */
export type ReplyRoute = { view: "home" | "new" | "thread" | "user" | "tag"; postHex?: string };

// ─── Compose drafts + submit gates ─────────────────────────────────────

// The persisted pre-submit drafts (reply text, thread title, thread body)
// live in `app/state.ts` as `drafts.pending*`: a render() rebuilds the form
// DOM from scratch, so the shell's input listeners save them there and this
// module restores them into the freshly-rendered boxes after every render.
// They are spent only when a submit confirms.

/** Restore the in-progress reply draft into a freshly rendered reply box. */
export function reapplyReplyDraft(): void {
  const replyInput = document.getElementById("reply-text") as HTMLTextAreaElement | null;
  if (!replyInput) return;
  if (drafts.pendingReplyDraft && replyInput.value !== drafts.pendingReplyDraft) {
    replyInput.value = drafts.pendingReplyDraft;
  }
  // Re-evaluate the reply submit gate now that the draft is back in place.
  gateReplyButton();
}

/** Restore the in-progress new-thread title + body into a freshly rendered
 *  form, and re-gate the Post Thread button. */
export function reapplyThreadDraft(): void {
  const title = document.getElementById("thread-title") as HTMLInputElement | null;
  const body = document.getElementById("thread-text") as HTMLTextAreaElement | null;
  if (title && drafts.pendingThreadTitle && title.value !== drafts.pendingThreadTitle) {
    title.value = drafts.pendingThreadTitle;
  }
  if (body && drafts.pendingThreadText && body.value !== drafts.pendingThreadText) {
    body.value = drafts.pendingThreadText;
  }
  gateThreadPostButton();
}

/**
 * The thread form's submit gate: Post Thread is enabled only when a title,
 * a body, AND ≥1 tag are present, AND any attached image is valid. Hoisted to
 * module scope so both the title/body/tag input listeners and the image
 * validation (gateImageButton) share the same rule.
 */
export function gateThreadPostButton(): void {
  const postBtn = document.getElementById("post-btn") as HTMLButtonElement | null;
  if (!postBtn) return;
  const title = (document.getElementById("thread-title") as HTMLInputElement)?.value.trim();
  const body = (document.getElementById("thread-text") as HTMLTextAreaElement)?.value.trim();
  let base = !!(title && body && ui.chosenTags.length > 0);
  // if an image is attached and it is currently known-invalid, stay disabled
  const img = pendingImageFeedback["thread-image-feedback"];
  if (img && img.ok !== null) base = base && img.ok === true;
  postBtn.disabled = !base;
}

/**
 * The reply form's submit gate: Post Reply is enabled when a body is present
 * AND any attached image is valid. Hoisted so both the text listener and the
 * image validation share the same rule.
 */
export function gateReplyButton(): void {
  const replyBtn = document.getElementById("reply-btn") as HTMLButtonElement | null;
  if (!replyBtn) return;
  const text = (document.getElementById("reply-text") as HTMLTextAreaElement)?.value.trim();
  let base = !!text;
  const img = pendingImageFeedback["reply-image-feedback"];
  if (img && img.ok !== null) base = base && img.ok === true;
  // v2 claim gate (D3): an unclaimed skeletonkey cannot reply — the button
  // stays dead until the claim is visible in the registry mirror.
  if (!hasClaimV2()) base = false;
  replyBtn.disabled = !base;
  // B3 (t_6866e5db, fix candidate c): the disabled button carries WHY it
  // is disabled. "Waiting for registry…" while the mirror has not landed
  // yet (claims set empty, mirror not loaded), the claim hint otherwise —
  // never a silent dead button.
  if (replyBtn.disabled) {
    replyBtn.title = waitingForRegistry() ? "waiting for registry…" : "claim a name to post (see the hint below)";
  } else {
    replyBtn.title = "";
  }
}

/**
 * ADR 0038 D1 amendment (2026-10-02): an unclaimed key opening a thread
 * sees a visible hint where the reply gate lives — the disabled Post
 * Reply button alone read as a dead form. Clicking the hint routes to the
 * claim surface (#/new renders the Claim Name modal for an unclaimed
 * key); no navigation away from intent: after claiming, the user can
 * return to the thread (the claim surface yields to compose as before).
 */

export function renderReplyClaimHint(): string {
  if (hasClaimV2() || !session.pubkeyBytes) return "";
  // B3 (t_6866e5db, fix candidate c): the transient "mirror hasn't
  // landed yet" state gets its OWN hint — not the claim prompt. The two
  // are indistinguishable to hasClaimV2() but mean opposite things to
  // the user: one resolves itself within a roundtrip, the other needs
  // the claim surface. A re-render fires when the mirror lands (the
  // runtime re-reads the registry on every registry update notification
  // and hooks.onStateChanged re-renders), so this hint never outlives
  // the loaded mirror.
  if (waitingForRegistry()) {
    return `<div class="reply-claim-hint" id="reply-claim-hint">waiting for registry…</div>`;
  }
  return `<div class="reply-claim-hint" id="reply-claim-hint">Your key has no claimed name yet — <a href="#/new" class="reply-claim-link" data-freenet-no-intercept data-claim-entry="reply-hint">claim a name to post</a>.</div>`;
}

// ─── WP4 v2 submit layer (ADR 0037 D3/D7) ──────────────────────────────
// The fan-out: one signed act → its deliveries (v2/compose.ts's assembly),
// flushed sequentially over the ONE WS. The outbox entry (per-post
// checklist) drives the Q2 pending state + reconnect retry.

function userShardIdOfV2(vk: Uint8Array): string {
  const { userShardIdOf } = v2conn();
  const b = bootstrap();
  return userShardIdOf(b, vk as Bytes32);
}

function tagInstanceIdV2(tag: string): string {
  const { tagInstanceId } = v2conn();
  return tagInstanceId(bootstrap(), tag);
}

function hexOf(b: Uint8Array): string {
  return [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
}

/** The thread's tags from the index state (reply fan-out's tag-shard ids). */
function v2IndexTagsForThread(threadIdHex: string): string[] {
  const idx = v2IndexStateRef();
  if (idx) {
    const entry = idx.threads.get(threadIdHex);
    if (entry) return entry.tags;
  }
  return [];
}

export function v2IndexStateRef() {
  // module-level mirror in runtime.ts
  return runtimeIndexState();
}

/** `>>0123abcd` refs typed in the reply box (post ids the quote targets). */
function extractReplyRefs(text: string): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(/>>[ ]?([0-9a-fA-F]{8})/g)) {
    const hex = m[1].toLowerCase();
    if (!out.includes(hex)) out.push(hex);
  }
  return out;
}


/**
 * OP submit (0036 D7 row 1): media PUT (already done by the caller) →
 * thread-shard PUT (empty state) → OP → tag-shards + index + user-shard.
 */
async function submitOpV2(input: {
  title: string;
  content: string;
  tags: string[];
  image: Uint8Array | null;
}): Promise<string | null> {
  const sess = v2Session();
  if (!sess) {
    ui.statusMsg = "Identity not ready";
    appHooks.render();
    return null;
  }
  const wire = await import("../v2/wire");
  const { buildPost, buildNotice, buildRegister, assembleOpDeliveries } = await import("../v2/compose");
  const { threadShardIdOf, threadShardParamsBytes, fetchThreadWasm } = await import("../v2/conn");
  const b = bootstrap();
  try {
    ui.statusMsg = "Posting…";
    appHooks.render();
    // 0. claim-first (D3): an unclaimed key auto-claims its display name
    //    before anything else rides the socket (ordering by the chain).
    if (!hasClaimV2()) {
      const { anonNameFor } = await import("../v2/gate");
      const nameToClaim = sess.displayName || anonNameFor(sess.vk);
      const ok = await fileClaimV2(nameToClaim);
      if (!ok) return null;
    }
    // 1. media first (optional): hosted before any peer renders the post.
    let media: { media_key: Bytes32; image_hash: Bytes32 } | null = null;
    if (input.image) {
      const packed = await uploadMediaContract(input.image);
      media = { media_key: bs58.decode(packed.keyB58), image_hash: blake3(input.image) };
    }
    // 2. the act + notices (ids derived client-side before any delivery)
    const post = buildPost(sess, { content: input.content, title: input.title, tags: input.tags, media });
    const threadId = wire.threadIdFromOp(post.body);
    const postId = wire.postIdFromSigningBytes(post.body);
    const notice = buildNotice(sess, threadId, postId, "Op", input.content);
    const register = buildRegister(sess, threadId, post.body); // tags ride body.tags
    // 3. thread-shard instantiation (PUT born-empty, then the OP delta).
    //    RAW PUT, deliberately NOT putIfMissing(): a fresh OP derives its
    //    instance id from a body carrying Date.now(), so every submit is a
    //    unique instance and the wedge's re-PUT case can't arise here — a
    //    probe would just add a fixed ~4 s to every post. (Re-PUTs happen
    //    where ids are content-addressed: media + shared shards.)
    // t_702c638c: new generations publish registry-BOUND shards — the
    // params' registry binding carries WP3 name binding (0036 D2) AND
    // the vote claim gate; an omitted instance here = the bootstrap
    // registry. Pre-fix registry-less instances accept no votes by
    // design (fail closed) — the one-more-generation pre-mint cost.
    const shardId = threadShardIdOf(b, threadId);
    const wasm = await fetchThreadWasm();
    await connV2().putThreadShard(wasm, threadShardParamsBytes(b, threadId), new Uint8Array(0));
    // 4. host the shared shards this delivery touches (probe-first — a
    //    re-PUT of a hosted instance wedges the node). The user-shard is
    //    per-author (first post hosts it); tag shards are content-
    //    addressed by tag name — both may not exist on this node yet.
    const userShardId = userShardIdOfV2(sess.vk);
    const tagShardIds = input.tags.map((t) => tagInstanceIdV2(t));
    const cc = connV2();
    await cc.putIfMissing(
      userShardId, await fetchUserShardWasm(),
      userShardParamsBytes(b, sess.vk as Bytes32), new Uint8Array(0),
    );
    for (let i = 0; i < tagShardIds.length; i++) {
      await cc.putIfMissing(
        tagShardIds[i], await fetchIndexWasm(),
        indexTagParamsBytes(b, input.tags[i]), new Uint8Array(0),
      );
    }
    // 5. UPDATEs are gated on the key carrying the contract code hash
    //    (freenet-core#4978): register every instance this delivery touches,
    //    exactly like the roundtrip does before its flush.
    const c = connV2();
    c.registerCodeHash(shardId, b.code_hashes.thread_shard);
    c.registerCodeHash(userShardId, b.code_hashes.user_shard);
    for (const t of tagShardIds) c.registerCodeHash(t, b.code_hashes.index);
    // Cross-thread quote targets (ADR 0035 D6, t_350579d3): refs typed in
    // the OP box resolve against ALL threads the client holds shard data
    // for. Same-thread targets are impossible in an OP (nothing else
    // exists in its own thread yet), so EVERY resolved ref is foreign:
    // it is EXCLUDED from the post_ref block (an OP's own shard holds
    // no other posts) and becomes a signed QuoteAttestation delivered
    // to the TARGET thread's shard. Dangling tokens stay display sugar
    // only — never block signing (0021 D5). Ordering per 0037: the
    // attestations ride the same outbox entry, appended after the
    // thread-delta (thread-delta-last).
    const crossThreadRefs: { postIdHex: string; threadIdHex: string }[] = [];
    for (const hex8 of extractReplyRefs(input.content)) {
      const hit = resolvePostRef(hex8, hexOf(threadId));
      if (!hit) continue; // dangling: degraded-but-valid, text-only
      if (hit.threadIdHex === hexOf(threadId)) {
        // Defensive: a self-quote inside a brand-new thread can only
        // target the OP itself (>>threadId's own hex8) — skip it; the
        // post_ref block stays empty for a fresh OP.
        continue;
      } else if (crossThreadRefs.length < MAX_POST_REFS) {
        crossThreadRefs.push(hit);
      }
    }
    const attTargets: { instanceB58: string; bytes: Uint8Array }[] = [];
    if (crossThreadRefs.length > 0) {
      const { buildQuoteAttestation } = await import("../v2/compose");
      for (const ref of crossThreadRefs) {
        const targetShardId = threadShardIdOf(b, bytesFromHex64(ref.threadIdHex));
        const att = buildQuoteAttestation(sess, postId, threadId, bytesFromHex64(ref.postIdHex));
        attTargets.push({ instanceB58: targetShardId, bytes: wire.envelopeQuoteAttestation(att) });
        // Code-hash gate (freenet-core#4978) for the foreign shard too.
        c.registerCodeHash(targetShardId, b.code_hashes.thread_shard);
      }
    }
    const targets = assembleOpDeliveries({
      post,
      register,
      notice,
      threadShardId: shardId,
      indexId: b.index_instance_b58,
      userShardId,
      tagShardIds,
      attestations: attTargets,
    });
    trackOutbox({
      postId: hexOf(postId),
      threadIdHex: hexOf(threadId), // ONE-ID: the OP's post id IS its thread id
      deliveries: targets.map((t) => ({
        label: t.label,
        instanceB58: t.instanceB58,
        bytes: t.bytes,
        state: "pending",
      })),
    });
    ui.statusMsg = "Posted — delivering…";
    appHooks.render();
    return hexOf(threadId);
  } catch (e) {
    console.error("[freechan:v2] OP submit failed:", e);
    ui.statusMsg = `Post failed: ${e}`;
    appHooks.render();
    return null;
  }
}

async function submitReplyV2(
  content: string,
  threadIdHex: string,
  image: Uint8Array | null,
): Promise<boolean> {
  const sess = v2Session();
  if (!sess) return false;
  const wire = await import("../v2/wire");
  const { buildPost, buildNotice, assembleReplyDeliveries } = await import("../v2/compose");
  const { threadShardIdOf } = await import("../v2/conn");
  const b = bootstrap();
  try {
    ui.statusMsg = "Posting…";
    appHooks.render();
    let media: { media_key: Bytes32; image_hash: Bytes32 } | null = null;
    if (image) {
      const packed = await uploadMediaContract(image);
      media = { media_key: bs58.decode(packed.keyB58), image_hash: blake3(image) };
    }
    // quote targets: refs typed in the box resolve against ALL threads
    // the client holds shard data for (ADR 0035 D6). Same-thread targets
    // sign into the post_ref block (MAX_POST_REFS=10); cross-thread
    // targets are EXCLUDED from the block and become QuoteAttestations
    // delivered to the TARGET thread's shard. Dangling tokens stay
    // display sugar only — never block signing (0021 D5).
    const currentThreadId = bytesFromHex64(threadIdHex);
    const sameThreadRefs: { post_id: Bytes32; thread_id: Bytes32 }[] = [];
    const crossThreadRefs: { postIdHex: string; threadIdHex: string }[] = [];
    for (const hex8 of extractReplyRefs(content)) {
      const hit = resolvePostRef(hex8, threadIdHex);
      if (!hit) continue; // dangling: degraded-but-valid, text-only
      if (hit.threadIdHex === threadIdHex) {
        sameThreadRefs.push({ post_id: bytesFromHex64(hit.postIdHex), thread_id: currentThreadId });
      } else if (crossThreadRefs.length < MAX_POST_REFS) {
        crossThreadRefs.push(hit);
      }
    }
    // A reply's post_refs are exactly the >>refs the text carries — the
    // reply-to-OP fallback is gone (no naked >>ref in the body unless the
    // user clicked/typed it).
    const post = buildPost(sess, { content, postRefs: sameThreadRefs, media });
    const postId = wire.postIdFromSigningBytes(post.body);
    const notice = buildNotice(sess, currentThreadId, postId, "Reply", content);
    const shardId = threadShardIdOf(b, currentThreadId);
    // the thread's tag set comes from the index's registered descriptor
    const threadTags = v2IndexTagsForThread(threadIdHex);
    const userShardId = userShardIdOfV2(sess.vk);
    const tagShardIds = threadTags.map((t) => tagInstanceIdV2(t));
    const rc = connV2();
    // Cross-thread attestations: sign each AFTER deriving this reply's
    // own post_id (compose flow per D6: derive → sign → send, no
    // round-trip wait), then ride them on the same outbox entry.
    const attTargets: { instanceB58: string; bytes: Uint8Array }[] = [];
    if (crossThreadRefs.length > 0) {
      const { buildQuoteAttestation } = await import("../v2/compose");
      for (const ref of crossThreadRefs) {
        const targetShardId = threadShardIdOf(b, bytesFromHex64(ref.threadIdHex));
        const att = buildQuoteAttestation(sess, postId, currentThreadId, bytesFromHex64(ref.postIdHex));
        attTargets.push({ instanceB58: targetShardId, bytes: wire.envelopeQuoteAttestation(att) });
        // Code-hash gate (freenet-core#4978) for the foreign shard too.
        rc.registerCodeHash(targetShardId, b.code_hashes.thread_shard);
      }
    }
    // host the replier's own user-shard + the thread's tag shards if this
    // node lacks them (probe-first; see submitOpV2's note on the wedge)
    await rc.putIfMissing(
      userShardId, await fetchUserShardWasm(),
      userShardParamsBytes(b, sess.vk as Bytes32), new Uint8Array(0),
    );
    for (let i = 0; i < tagShardIds.length; i++) {
      await rc.putIfMissing(
        tagShardIds[i], await fetchIndexWasm(),
        indexTagParamsBytes(b, threadTags[i]), new Uint8Array(0),
      );
    }
    // code-hash gate (freenet-core#4978): register every delivery target
    rc.registerCodeHash(shardId, b.code_hashes.thread_shard);
    rc.registerCodeHash(userShardId, b.code_hashes.user_shard);
    for (const t of tagShardIds) rc.registerCodeHash(t, b.code_hashes.index);
    const targets = assembleReplyDeliveries({
      post,
      notice,
      threadShardId: shardId,
      indexId: b.index_instance_b58,
      userShardId,
      threadTagIds: tagShardIds,
      attestations: attTargets,
    });
    trackOutbox({
      postId: hexOf(postId),
      threadIdHex, // the self-heal seam: the reply's shard is named here
      deliveries: targets.map((t) => ({
        label: t.label,
        instanceB58: t.instanceB58,
        bytes: t.bytes,
        state: "pending",
      })),
    });
    ui.statusMsg = "Posted — delivering…";
    appHooks.render();
    return true;
  } catch (e) {
    console.error("[freechan:v2] reply submit failed:", e);
    ui.statusMsg = `Reply failed: ${e}`;
    appHooks.render();
    return false;
  }
}

// ─── Event handlers: thread form + reply form ─────────────────────────

/** The board-ban send gate (t_7ea70a42): a banned session sends nothing,
 *  and the pre-index window (ban set unknown) refuses honestly instead of
 *  firing a delta. One shared block for every compose submit path. */
function refuseIfBoardBanned(action: string): boolean {
  const banWhy = boardBanWhy();
  if (banWhy) {
    ui.statusMsg = banWhy;
    appHooks.render();
    return true;
  }
  if (boardBanListLoading()) {
    ui.statusMsg = `Waiting for the board ban list — try again (${action})`;
    appHooks.render();
    return true;
  }
  return false;
}

/** Return whether a session identity is active (ADR 0012: block until login). */
function requireIdentity(action: string): boolean {
  if (!session.sessionName || !session.pubkeyBytes || !session.sessionSeed) {
    ui.statusMsg = `Log in with your SkeletonKey first (${action} is gated)`;
    appHooks.render();
    return false;
  }
  return true;
}

/** Render the chosen-tag chips in the new-thread form (ADR 0025 D8). */
export function renderChosenTags(): string {
  return ui.chosenTags
    .map((t) => `<span class="tag-chosen-chip">${escapeHtml(t)} <button type="button" class="tag-chip-remove" data-tag="${escapeHtml(t)}">×</button></span>`)
    .join("");
}

/** Update the chosen-tags display after add/remove, re-binding remove buttons. */
export function refreshChosenTags(): void {
  const el = document.getElementById("thread-tag-chosen");
  if (el) {
    el.innerHTML = renderChosenTags();
    el.querySelectorAll<HTMLButtonElement>(".tag-chip-remove").forEach((btn) => {
      btn.addEventListener("click", () => {
        const t = btn.dataset.tag!;
        ui.chosenTags = ui.chosenTags.filter((x) => x !== t);
        refreshChosenTags();
      });
    });
  }
  // Re-enable/disable the add button + mark already-chosen options.
  const sel = document.getElementById("thread-tag-select") as HTMLSelectElement | null;
  const addBtn = document.getElementById("thread-tag-add") as HTMLButtonElement | null;
  if (sel) {
    for (const opt of Array.from(sel.options)) {
      const disabled = opt.value !== "" && ui.chosenTags.includes(opt.value);
      opt.disabled = disabled;
      if (opt.disabled && sel.value === opt.value) sel.value = "";
    }
  }
  if (addBtn) addBtn.disabled = ui.chosenTags.length >= 5;
  // ADR 0026 D8 + image early-fail: re-gate the Post Thread button.
  gateThreadPostButton();
}

/** ADR 0025 D8: add the currently-selected registry tag to the chosen-set. */
export function onTagAddClick(): void {
  const sel = document.getElementById("thread-tag-select") as HTMLSelectElement | null;
  if (!sel || !sel.value) return;
  if (ui.chosenTags.length >= 5) {
    ui.statusMsg = "Up to 5 tags per thread";
    appHooks.render();
    return;
  }
  if (!ui.chosenTags.includes(sel.value)) {
    ui.chosenTags.push(sel.value);
  }
  sel.value = "";
  refreshChosenTags();
  ui.statusMsg = "";
}

let submittingThread = false;

export async function onNewThreadClick() {
  // Re-entry guard: a second click mid-submit re-runs putIfMissing for the
  // SAME user-shard/tag instances while the first submit's PUTs are still
  // in flight — the re-PUT wedges the node's op pipeline and every queued
  // request (including the claim retry) times out. The slow first post
  // (30-60 s cold instantiates) makes this double-click likely.
  if (submittingThread) {
    ui.statusMsg = "Already posting — wait for the current submit to finish.";
    appHooks.render();
    return;
  }
  const postBtn = document.getElementById("post-btn") as HTMLButtonElement | null;
  if (postBtn) postBtn.disabled = true;
  submittingThread = true;
  try {
    await doNewThreadSubmit();
  } finally {
    submittingThread = false;
    // re-gate (render() rebuilds the button; also restore disabled state)
    gateThreadPostButton();
  }
}

export async function doNewThreadSubmit(): Promise<void> {
  const titleInput = document.getElementById("thread-title") as HTMLInputElement;
  const textArea = document.getElementById("thread-text") as HTMLTextAreaElement;
  const imageInput = document.getElementById("thread-image") as HTMLInputElement;
  const title = titleInput.value.trim();
  const text = textArea.value.trim();
  if (!requireIdentity("posting a new thread")) return;
  if (refuseIfBoardBanned("posting a new thread")) return;
  if (!text) {
    ui.statusMsg = "Post body required";
    appHooks.render();
    return;
  }
  if (!title) {
    ui.statusMsg = "Thread title required";
    appHooks.render();
    return;
  }
  // ADR 0025 (amended): every thread needs ≥1 tag. Gate submission on the
  // chosen-set being non-empty (mirrors the contract's mandatory-tag rule).
  if (ui.chosenTags.length === 0) {
    ui.statusMsg = "Select at least one tag for the thread (every thread needs ≥1 tag)";
    appHooks.render();
    return;
  }
  if (!session.sessionSeed || !session.pubkeyBytes) {
    ui.statusMsg = "Identity not ready yet";
    appHooks.render();
    return;
  }
  if (!isV2Connected()) {
    ui.statusMsg = "Not connected to Freenet node";
    appHooks.render();
    return;
  }

  let image: Uint8Array | null = null;
  if (imageInput.files && imageInput.files[0]) {
    image = new Uint8Array(await imageInput.files[0].arrayBuffer());
    const tooLarge = imageTooLargeMessage(image.length);
    if (tooLarge) {
      ui.statusMsg = tooLarge;
      appHooks.render();
      return;
    }
  }

  // D3 (ADR 0038): the chosen-set is cleared only AFTER the submit
  // succeeds — a failed submit leaves the form exactly as the user left
  // it (drafts are client-owned until delivery confirms).
  const chosen = ui.chosenTags;
  const threadHex = await submitOpV2({ title, content: text, tags: chosen, image });
  if (threadHex) {
    ui.chosenTags = []; // ADR 0025 D8: reset the chosen-set for the next post
    // Spend the title/body draft too — the just-posted text must not
    // resurrect into the NEXT compose (reapplyThreadDraft refills the
    // form from these on every re-render; the reply path spends its
    // draft the same way). user hit this on the test machine 10-05: the second
    // "+ New thread" came up pre-filled with the first post's title/body.
    drafts.pendingThreadTitle = "";
    drafts.pendingThreadText = "";
    // spend the attachment state too — the held File and its feedback must
    // not resurrect into the NEXT compose (pendingImageFiles survives renders
    // by design; only confirmed success clears it here)
    pendingImageFiles["thread-image-feedback"] = null;
    delete pendingImageFeedback["thread-image-feedback"];
    // the new thread's OP is addressable by its post hex (0037 routes)
    const { postSigningBytes, postIdFromSigningBytes } = await import("../v2/wire");
    void postSigningBytes; void postIdFromSigningBytes;
    window.location.hash = `#/p/${threadHex.slice(0, 8)}`;
  } else {
    // submit failed: restore the user's tag selection (D3)
    ui.chosenTags = [...new Set([...ui.chosenTags, ...chosen])];
  }
}

export async function onReplyClick(route: ReplyRoute): Promise<void> {
  if (route.view !== "thread") return;
  const textArea = document.getElementById("reply-text") as HTMLTextAreaElement;
  const imageInput = document.getElementById("reply-image") as HTMLInputElement | null;
  // A re-render between the click and this lookup (claim gate, socket
  // events) can leave the old button's handler firing against a DOM that
  // no longer holds the reply form — bail instead of crashing.
  if (!textArea || !imageInput) return;
  const text = textArea.value.trim();
  if (!requireIdentity("replying")) return;
  // t_7ea70a42: the ban refuse comes BEFORE the claim message — a banned
  // unclaimed key gets the ban truth, not the claim detour.
  if (refuseIfBoardBanned("replying")) return;
  if (!hasClaimV2()) {
    ui.statusMsg = "Claim a name first (your key has no registry claim yet)";
    appHooks.render();
    return;
  }
  if (!text) {
    ui.statusMsg = "Reply text required";
    appHooks.render();
    return;
  }
  if (!session.sessionSeed || !session.pubkeyBytes) {
    ui.statusMsg = "Identity not ready yet";
    appHooks.render();
    return;
  }
  if (!isV2Connected()) {
    ui.statusMsg = "Not connected to Freenet node";
    appHooks.render();
    return;
  }

  let image: Uint8Array | null = null;
  if (imageInput.files && imageInput.files[0]) {
    image = new Uint8Array(await imageInput.files[0].arrayBuffer());
    const tooLarge = imageTooLargeMessage(image.length);
    if (tooLarge) {
      ui.statusMsg = tooLarge;
      appHooks.render();
      return;
    }
  }

  // v2 (0037): reply → thread-shard by thread_id + index notice + user-shard.
  // The replied-to post: explicit >>refs in the text, else the OP thread page.
  const pg = pageData.get("thread:" + route.postHex);
  const threadIdHex = pg && pg.kind === "thread" ? pg.threadIdHex : null;
  const td = threadIdHex ? data.threadData.get(threadIdHex) : null;
  if (!threadIdHex || !td?.op) {
    ui.statusMsg = "Thread not resolved yet — try again in a moment";
    appHooks.render();
    return;
  }
  // UX rule (user, 2026-09-29): an explicit >>ref IS the replied-to post;
  // NO explicit ref means NO post_ref — the reply rides thread_id alone.
  // The old fallback (reply-to-OP) signed a naked >>OPhex into the body,
  // which rendered as an auto-appended ref line the user never typed.
  // D3: the form's state is spent only when the submit CONFIRMS. A failed
  // upload/submit must leave text AND attachment intact for the retry —
  // the 2026-10-02 test machine seal lost both silently here (text cleared
  // before the await; the image's FileList gone after the failure's
  // re-render while the ✓ feedback still claimed otherwise).
  const ok = await submitReplyV2(text, threadIdHex, image);
  if (ok) {
    drafts.pendingReplyDraft = ""; // the reply was submitted; the draft is spent
    clearSelectedImage(imageInput, "reply-image-feedback", "reply-btn");
    appHooks.render(); // sync the live form to the spent state (the submit's own
                         // renders refilled the draft/attachment while in flight)
  }
}
