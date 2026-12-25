/**
 * Vote controls: the post vote pair (t_0b4bebe7, R7) and the profile
 * author-vote pair (t_b7cda3e3, R6/R7), with the claim gate both consult
 * (t_702c638c defense in depth, ruled shape t_5545d248).
 *
 * Extracted from `main.ts` (card 3/6 of the main.ts split) as a PURE MOVE:
 * same function bodies, same strings, same order of side effects. The only
 * edits are the module boundary itself — re-renders go through
 * `appHooks.render()`, because an extracted module must never import
 * `main.ts`. The shell keeps the render shell and the event wiring:
 * `attachEventListeners` dispatches the data-vote / data-author-vote clicks
 * into `onVoteClick` / `onAuthorVoteClick` here.
 *
 * Dependency direction: `app/*` -> `v2/*`, never `app/*` -> `main.ts`.
 */
import { anonNameFor } from "../v2/gate";
import {
  bootstrap,
  connV2,
  trackOutbox,
  v2conn,
  claims as v2Claims,
  boardBanWhy,
  boardBanListLoading,
} from "../v2/runtime";
import { hasClaimV2, v2Session, waitingForRegistry } from "./identity";
import { appHooks, data, ui } from "./state";
import { bytesFromHex64 } from "./dom";

/** The board-ban refuse (t_7ea70a42), shared by both vote handlers: a
 *  banned session votes nothing (the client gate is stricter than the
 *  contract — the board ban does not gate votes contract-side), and the
 *  pre-index window refuses honestly instead of firing a delta. Returns
 *  true when the click was refused. */
function refuseIfBoardBannedVote(): boolean {
  const banWhy = boardBanWhy();
  if (banWhy) {
    ui.statusMsg = banWhy;
    appHooks.render();
    return true;
  }
  if (boardBanListLoading()) {
    ui.statusMsg = "Waiting for the board ban list — try again";
    appHooks.render();
    return true;
  }
  return false;
}

/**
 * Cast one vote (t_0b4bebe7, R7): ONE signed VoteRecord delta to ONE
 * shard — the post's thread-shard (VoteTarget::Post) or the author's
 * user-shard (VoteTarget::Author). Delivered via the outbox (retry on
 * reconnect), paced like any delta by sendDelta's SEND_PACE_MS.
 * READ-ONLY math-free wiring: the vote is recorded; the scoring on top
 * is a later card (user scoping 2026-10-15).
 */
export async function onVoteClick(
  postHex: string,
  approve: boolean,
): Promise<void> {
  const sess = v2Session();
  if (!sess) {
    ui.statusMsg = "Identity not ready";
    appHooks.render();
    return;
  }
  // t_702c638c defense in depth: the contract rejects unclaimed voters
  // outright (R6/R7: admitted AND claimed) — the UI must not even offer
  // the delta. Mirror-not-loaded is transient, do not error over it.
  if (!hasClaimV2()) {
    ui.statusMsg = waitingForRegistry()
      ? "Waiting for the registry mirror — try again"
      : "Claim a name to vote (votes need an admitted AND claimed identity)";
    appHooks.render();
    return;
  }
  if (refuseIfBoardBannedVote()) return;
  const { buildVote, voteDelivery } = await import("../v2/compose");
  const b = bootstrap();
  try {
    // Post-vote: the target thread-shard derives from the post's owning
    // thread — the thread whose shard cache holds the post (this card is
    // only rendered inside a thread view; every thread here IS a shard).
    let firstThread: string | null = null;
    let owningThread: string | undefined;
    for (const tid of data.threadData.keys()) {
      firstThread = tid;
      break;
    }
    const threadIdHex: string | null = firstThread;
    for (const [tid, td] of data.threadData) {
      const cands: string[] = td.opHex ? [td.opHex, ...td.replies.keys()] : [...td.replies.keys()];
      // EXACT match only (t_0b4bebe7, 2026-10-19): data-vote-target and the
      // shard cache both carry full 64-hex ids, so the old bidirectional
      // startsWith could only ever FALSE-POSITIVE — e.g. a reply hex
      // prefix-matching inside an unladen thread and routing the vote to
      // the wrong shard (the two-voters-tally divergence). A vote for an
      // unknown post is rejected by the shard (ADR 0033), so a missed
      // exact match degrades honestly instead of mis-routing.
      if (cands.some((p) => p === postHex)) {
        owningThread = tid;
        break;
      }
    }
    const tid = owningThread ?? threadIdHex;
    if (!tid) {
      ui.statusMsg = "Thread not loaded — cannot vote yet";
      appHooks.render();
      return;
    }
    const shardId = v2conn().threadShardIdOf(b, bytesFromHex64(tid));
    const record = buildVote(sess, { Post: bytesFromHex64(postHex) }, approve);
    const rc = connV2();
    rc.registerCodeHash(shardId, b.code_hashes.thread_shard);
    trackOutbox({
      // Votes aren't posts — the outbox key is a unique event id, not a
      // content-derived id. threadIdHex rides for the self-heal seam.
      postId: `vote-${postHex}-${Date.now()}`,
      threadIdHex: tid,
      deliveries: voteDelivery(record, shardId).map((t) => ({
        label: t.label,
        instanceB58: t.instanceB58,
        bytes: t.bytes,
        state: "pending" as const,
      })),
    });
    // Status message (t_bc19019d, user terminology 2026-10-20): the literal
    // wire semantics (R7 approve: bool) name the pair — 'approved' /
    // 'disapproved' — with the hex8 post reference in front, same shape as
    // other post-referencing UI strings.
    ui.statusMsg = approve
      ? `Post #${postHex.slice(0, 8)} approved`
      : `Post #${postHex.slice(0, 8)} disapproved`;
    appHooks.render();
  } catch (err) {
    ui.statusMsg = `vote failed: ${err instanceof Error ? err.message : String(err)}`;
    appHooks.render();
  }
}

/**
 * Cast one AUTHOR-level vote (t_b7cda3e3, R6/R7): ONE signed VoteRecord
 * with target `VoteTarget::Author` delivered to that author's user-shard
 * — the one legitimate cross-member write — paced like any delta by
 * sendDelta's SEND_PACE_MS. The profile header pair is its only surface
 * (post voting stays in thread view). READ-ONLY math-free wiring: the
 * raw tally is the count of winning records per voter, derived at render.
 */
export async function onAuthorVoteClick(
  authorVkHex: string,
  approve: boolean,
  displayName = "",
): Promise<void> {
  const sess = v2Session();
  if (!sess) {
    ui.statusMsg = "Identity not ready";
    appHooks.render();
    return;
  }
  // t_702c638c defense in depth: the contract rejects unclaimed voters
  // outright (R6/R7: admitted AND claimed) — the UI must not even offer
  // the delta. Mirror-not-loaded is transient, do not error over it.
  if (!hasClaimV2()) {
    ui.statusMsg = waitingForRegistry()
      ? "Waiting for the registry mirror — try again"
      : "Claim a name to vote (votes need an admitted AND claimed identity)";
    appHooks.render();
    return;
  }
  if (refuseIfBoardBannedVote()) return;
  try {
    const { buildVote, voteDelivery } = await import("../v2/compose");
    const b = bootstrap();
    const vk = bytesFromHex64(authorVkHex);
    const shardId = v2conn().userShardIdOf(b, vk);
    const record = buildVote(sess, { Author: vk }, approve);
    const rc = connV2();
    rc.registerCodeHash(shardId, b.code_hashes.user_shard);
    trackOutbox({
      // Votes aren't posts — the outbox key is a unique event id, not a
      // content-derived id. authorVkHex rides for the confirm self-heal
      // (that author's profile re-fetches its tally in place).
      postId: `vote-author-${authorVkHex.slice(0, 8)}-${Date.now()}`,
      authorVkHex,
      deliveries: voteDelivery(record, shardId).map((t) => ({
        label: "vote-author",
        instanceB58: t.instanceB58,
        bytes: t.bytes,
        state: "pending" as const,
      })),
    });
    // Status message (t_bc19019d's recorded future-note + user terminology
    // 2026-10-20): author-level votes name the POSTER, never a post. The
    // profile page is name-addressed, so its own heading name IS the
    // registered name of this author — the button carries it across. Two
    // fallbacks for non-profile callers: the registry mirror's claim for
    // the key, then the deterministic anon handle (an unclaimed author key
    // has no registry row — the anon name is the only name it has).
    const posterName =
      displayName || v2Claims.get(authorVkHex) || anonNameFor(vk);
    ui.statusMsg = approve
      ? `Poster #${posterName} approved`
      : `Poster #${posterName} disapproved`;
    appHooks.render();
  } catch (err) {
    ui.statusMsg = `vote failed: ${err instanceof Error ? err.message : String(err)}`;
    appHooks.render();
  }
}
