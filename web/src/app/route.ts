/**
 * Route parsing and post-ref resolution — extracted from `main.ts` (card 5/6
 * of the split). Pure lookups: no DOM writes, no loads, no state mutation.
 *
 * `resolvePostRef` moved here from `app/compose.ts` in the same pass, where it
 * was a private lookup helper inside the compose domain; it belongs with the
 * router tables because it resolves a `>>hex8` token against the shard cache,
 * not against anything compose owns.
 *
 * Dependency direction: `app/*` → `v2/*`, never `app/*` → `main.ts`.
 */

import { data } from "./state";
import { pendingOutboxPosts } from "../v2/runtime";
import type { Route } from "../v2/router";

// ─── Hash-Based Routing (ADR 0003) ─────────────────────────────────────

// ONE `Route` union in the tree: it lives in `v2/router.ts` (which also
// carries the id-display helpers). This module owns the LIVE parser —
// `window.location.hash` → route — and re-exports the type so the
// `app/*` import sites stay as they were. The byte-identical duplicate
// union that used to be declared here was folded into the v2 one
// (t_23161827); do not re-declare it.
export type { Route };

export function parseRoute(): Route {
  const hash = window.location.hash;
  if (hash === "#/new") return { view: "new" };
  // 0037: single-post deep-link `#/p/<hex>`. The post 8-hex is the route
  // itself; resolution (hex → thread via the index, then the thread-shard
  // GET) is async — the thread view shows a loading state, then the thread
  // scrolled to the post, or "Post not found" (0021 D5's self-healing).
  const postMatch = hash.match(/^#\/p\/([0-9a-f]{8})$/);
  if (postMatch) {
    return { view: "thread", postHex: postMatch[1].toLowerCase() };
  }
  // ADR 0025 D5: `#/t/<tag>`. Tags are URL-safe by construction
  // ([a-z0-9-], validated by the contract), so match the raw token with no
  // encoding/decoding. Falls through to home if the segment is empty.
  // Trailing slash optional: sofiechan's canonical tag URL carries it
  // (/t/<tag>/); a strict regex silently routed the slash form HOME.
  const tagMatch = hash.match(/^#\/t\/([a-z0-9-]+)\/?$/);
  if (tagMatch) {
    return { view: "tag", tag: tagMatch[1] };
  }
  // ADR 0024 D1: `#/u/<name>` — the name is URL-safe by construction
  // (gateway restricts to [A-Za-z0-9_]+), so match the raw token with no
  // encoding/decoding. A name with no posts renders the "no posts found"
  // empty state (manual/stale URL only; normal navigation always yields
  // >=1 post). Falls through to home if the segment is empty.
  const userMatch = hash.match(/^#\/u\/([A-Za-z0-9_]+)\/?$/);
  if (userMatch) {
    return { view: "user", name: userMatch[1] };
  }
  return { view: "home" };
}

/** Resolve an >>hex8 token against EVERY thread the client holds shard
 *  data for (ADR 0035 D6: the client is the only expandable point of the
 *  display sugar). Returns the target's FULL 64-hex post id and its
 *  owning thread_id — which for same-thread targets equals the thread
 *  being replied in (behavior-identical to the old current-thread-only
 *  scan; the cross-thread case is the new coverage). */
export function resolvePostRef(
  hex8: string,
  currentThreadIdHex: string,
): { postIdHex: string; threadIdHex: string } | null {
  // OWN-THREAD-FIRST (2026-10-19): the focus thread's cache is scanned
  // before the rest so an 8-hex token resolves against the thread the
  // reply was written in whenever it CAN resolve there — the cross-thread
  // scan only gets tokens the focus cache can't expand.
  const focusTd = data.threadData.get(currentThreadIdHex);
  if (focusTd) {
    const cands: string[] = focusTd.opHex ? [focusTd.opHex, ...focusTd.replies.keys()] : [...focusTd.replies.keys()];
    for (const full of cands) {
      if (full.startsWith(hex8)) return { postIdHex: full, threadIdHex: currentThreadIdHex };
    }
  }
  for (const [tid, td] of data.threadData) {
    if (tid === currentThreadIdHex) continue;
    const cands: string[] = td.opHex ? [td.opHex, ...td.replies.keys()] : [...td.replies.keys()];
    for (const full of cands) {
      if (full.startsWith(hex8)) return { postIdHex: full, threadIdHex: tid };
    }
  }
  // Last resort: the CURRENT thread's pending OP (a reply quoting the OP
  // the user just posted, whose shard state is still delivering — the
  // OP id is content-derived and final, ONE-ID with its thread).
  if (hex8 === currentThreadIdHex.slice(0, 8)) {
    for (const { postId } of pendingOutboxPosts()) {
      if (postId === currentThreadIdHex) {
        return { postIdHex: postId, threadIdHex: currentThreadIdHex };
      }
    }
  }
  return null;
}
