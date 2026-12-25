// WP4 v2 renderers (ADR 0037 D2) — sofiechan-parity markup matching the
// v1 stylesheet classes (Q5: carry the CSS as-is). Self-contained: no
// imports from main.ts (no cycle); escape/relative-time helpers are
// deliberate small copies of the v1 helpers.
//
// Pending state (Q2): no per-post chrome in the normal flow. A post with
// unconfirmed deliveries renders at reduced opacity with a tiny
// "…delivering" dot; all-confirmed renders identically to everyone
// else's (no-badge IS the confirmed state). Stuck/retry: the dot
// becomes a clickable retry affordance. Reload-recoverable: the
// client-held outbox re-marks pending posts after a reload.

import type { PageData, TagCard } from "./pages";
import { postV2Id, key32Hex, postVoteCounts, type ThreadShardClient, type PostV2Client } from "./states";
import { PAGE_SIZE } from "./pages";
import { outboxFor, isPostPending, voteGateWhy, boardBanWhy } from "./runtime";
import type { OutboxEntry } from "./compose";
import { keywordsLine } from "./keywords.js";
import { renderTombstoneRecordArmor } from "./tombstone.js";

// ─── Small shared helpers (v1 parity) ─────────────────────────────────

/** Numeric epoch-seconds view of a wire timestamp (u64 numerics can
 *  arrive as BigInt via cbor-x; coerce once, reuse everywhere). */
export function tsNum(ts: number | bigint): number {
  return typeof ts === "bigint" ? Number(ts) : ts;
}

export function escapeHtml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function relativeTime(ts: number): string {
  // u64 wire numerics can arrive as BigInt (ciborium -> cbor-x); coerce
  // defensively so a missed decode-boundary coercion can't wedge rendering.
  if (typeof ts === "bigint") ts = Number(ts);
  const now = Date.now() / 1000;
  const d = now - ts;
  if (d < 60) return "just now";
  if (d < 3600) return `${Math.floor(d / 60)}m ago`;
  if (d < 86400) return `${Math.floor(d / 3600)}h ago`;
  if (d < 2592000) return `${Math.floor(d / 86400)}d ago`;
  // mo/y buckets aligned with v1's relativeTime (main.ts): the two
  // renderers must agree on any given timestamp's label.
  if (d < 31536000) return `${Math.floor(d / 2592000)}mo ago`;
  return `${Math.floor(d / 31536000)}y ago`;
}

/** `20260928T143001Z` — UTC, compact, no punctuation beyond T/Z (the v1
 *  isoBasic shape, copied for render.ts self-containment). Hover title
 *  for post timestamps: the calendar date behind "3mo ago". */
export function isoBasic(ts: number | bigint): string {
  const d = new Date(tsNum(ts) * 1000);
  const p = (n: number) => n.toString().padStart(2, "0");
  return (
    d.getUTCFullYear().toString() +
    p(d.getUTCMonth() + 1) +
    p(d.getUTCDate()) +
    "T" +
    p(d.getUTCHours()) +
    p(d.getUTCMinutes()) +
    p(d.getUTCSeconds()) +
    "Z"
  );
}

/** `>>hex8` refs + URLs linkified (full thread view / previews). */
export function linkifyRefs(escaped: string): string {
  return escaped
    .replace(/&gt;&gt;([0-9a-f]{8})/g, (_m, hex) => `<a class="quoteref" data-linkid="${hex}" data-freenet-no-intercept href="#/p/${hex}">&gt;&gt;${hex}</a>`)
    .replace(/(https?:\/\/[^\s<]+)/g, (url) => {
      const safeHref = url.replace(/&/g, "&amp;").replace(/"/g, "&quot;");
      return `<a href="${safeHref}" rel="noreferrer noopener" target="_blank">${url}</a>`;
    });
}

/** Greentext + linkified content for the hover preview body (0021 D2:
 *  the popup mirrors v1's renderContent — greentext lines + nested >>refs
 *  linkified). Thread-view bodies keep their existing renderer. */
export function renderPreviewContent(content: string): string {
  return renderContentV2(content);
}

/** Post text bodies — v1 renderContent parity (0021 D2, commit 2007f0f):
 *  HTML-escape, linkify URLs + `>>hex8` refs, then wrap any line starting
 *  with `>` (but not `>>`) in a .quote span — sofiechan's quote green
 *  #88aa77 via --green, which styles.css already carries. Exported for
 *  tests; used by every v2 post-body render site. */
export function renderContentV2(content: string): string {
  const withLinks = linkifyRefs(escapeHtml(content));
  return withLinks
    .split("\n")
    .map((line) =>
      line.startsWith("&gt;") && !line.startsWith("&gt;&gt;")
        ? `<span class="quote">${line}</span>`
        : line,
    )
    .join("\n");
}

function shortAuthor(authorName: string | null, authorHex: string): string {
  return authorName ?? `anon_${authorHex.slice(0, 8)}`;
}

/** Backlink record derived per thread render (0021 D4 + 0035 D6): the
 *  posts that reference a target, each as { hex8, authorHex, inThread }.
 *  Sources: same-thread signed post_ref blocks + the shard's stored
 *  backlinks (QuoteAttestations, cross-thread). Tombstoned/banned
 *  sources are skipped — dead posts backlink nothing. */
export interface Backlink {
  sourceHex8: string;
  sourceFullHex: string;
  authorHex: string;
  /** true when the quoting post lives in ANOTHER thread */
  crossThread: boolean;
}

/** Build the target→backlinks map for ONE thread (its own posts + its
 *  stored attestations). One pass per shard load, cached by the caller —
 *  never per-render (D4's compute-once rule). */
export function buildBacklinks(st: ThreadShardClient): Map<string, Backlink[]> {
  const byTarget = new Map<string, Backlink[]>();
  const push = (targetFullHex: string, bl: Backlink) => {
    const key = targetFullHex.slice(0, 8);
    const list = byTarget.get(key) ?? [];
    if (!list.some((x) => x.sourceFullHex === bl.sourceFullHex)) list.push(bl);
    byTarget.set(key, list);
  };
  // Same-thread: the signed post_ref blocks of every post in THIS shard.
  const entries: [string, PostV2Client][] = [];
  if (st.opHex && st.op) entries.push([st.opHex, st.op]);
  for (const [hex, p] of st.replies) entries.push([hex, p]);
  for (const [srcHex, p] of entries) {
    for (const ref of p.body.postRefPairs) {
      // This shard only holds its own thread's refs; a foreign thread_id
      // in a post_ref block would be malformed — treat as same-thread.
      push(ref.post, {
        sourceHex8: srcHex.slice(0, 8),
        sourceFullHex: srcHex,
        authorHex: p.body.authorHex,
        crossThread: false,
      });
    }
  }
  // Cross-thread: the shard's stored QuoteAttestations (target_post_id →
  // attestations). The SOURCE post lives in another thread; the link
  // still deep-links by hex8 (#/p/<hex> resolves the containing thread).
  for (const [tgt, atts] of st.backlinks ?? []) {
    // tgt is ALREADY full 64-hex (decodeThreadShardState normalizes keys)
    const targetFullHex = tgt;
    for (const att of atts) {
      push(targetFullHex, {
        sourceHex8: key32Hex(att.source_post_id).slice(0, 8),
        sourceFullHex: key32Hex(att.source_post_id),
        authorHex: key32Hex(att.author),
        crossThread: true,
      });
    }
  }
  return byTarget;
}

/** `referenced by: >>AAAA >>BBBB` h4 block (0021 D4) — bottom of the
 *  target's post card, thread view only. Empty string when no backlinks
 *  (absence is the normal case; never render an empty heading). */
export function renderBacklinks(backlinks: Backlink[] | undefined): string {
  if (!backlinks || backlinks.length === 0) return "";
  const links = backlinks
    .map(
      (bl) =>
        `<a class="quoteref backlink" data-linkid="${bl.sourceHex8}" data-freenet-no-intercept href="#/p/${bl.sourceHex8}"${
          bl.crossThread ? ` title="from another thread"` : ``
        }>&gt;&gt;${bl.sourceHex8}</a>`,
    )
    .join(" ");
  return `<h4 class="referenced-by">referenced by: ${links}</h4>`;
}

/** Deterministic pastel chip background for a pseudonym — v1 chipColor
 *  (main.ts) carried over so BOTH renderers agree per nym: first 3 bytes
 *  of the author key, each mixed toward light (0.6c+160, clamp 255), hex
 *  triple. The text stays pinned near-black in CSS; only the background
 *  differs per nym (sofiechan per-nym colors). */
export function chipColorPublic(authorHex: string): string {
  return chipColor(authorHex);
}

export function relativeTimePublic(ts: number): string {
  return relativeTime(ts);
}

function chipColor(authorHex: string): string {
  const mix = (c: number) => Math.min(255, Math.round(c * 0.6 + 160));
  const hex = (n: number) => n.toString(16).padStart(2, "0");
  const r = parseInt(authorHex.slice(0, 2), 16);
  const g = parseInt(authorHex.slice(2, 4), 16);
  const b = parseInt(authorHex.slice(4, 6), 16);
  return `#${hex(mix(r))}${hex(mix(g))}${hex(mix(b))}`;
}

// ─── Post card (thread view) ──────────────────────────────────────────

function pendingChrome(postHex: string): string {
  const entry = outboxFor(postHex);
  if (!entry) return "";
  const failed = entry.deliveries.filter((d) => d.state === "failed");
  if (failed.length > 0) {
    // A refused delivery carries the contract's own wording (t_76104c7c);
    // put it in the tooltip so the chip says WHY, not just that something
    // went wrong. The status line names the reason at the moment it happens.
    const why = failed.find((d) => d.reason)?.reason;
    const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;");
    const title = why
      ? `refused: ${why} (retry now)`
      : `${failed.length} delivery(ies) failed — retry now`;
    return `<span class="deliver-retry clickable" data-retry-post="${postHex}" title="${esc(title)}">retry</span>`;
  }
  // B3 (t_6866e5db, fix candidate b): the dot carries its real state —
  // "delivering…" while deliveries are in flight, "queued — waiting for
  // <target>" when the flush already timed out against a target that is
  // still cold-instantiating. Silence (a bare pulsing dot with no label)
  // was the product-visible lockout B3 flagged.
  return `<span class="deliver-dot" title="${pendingTooltip(entry)}">…</span>`;
}

/** One-line honest state for the deliver-dot's title: which deliveries
 *  remain, and whether they are queued (timed out against a cold target)
 *  or still unattempted. Rendered into an HTML title attribute — quotes
 *  escaped. */
function pendingTooltip(entry: OutboxEntry): string {
  const pending = entry.deliveries.filter((d) => d.state !== "confirmed");
  const queued = pending.filter((d) => d.state === "queued");
  const targets = [...new Set(queued.map((d) => shortTarget(d.label)))];
  const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;");
  if (queued.length > 0) {
    const head =
      pending.length === queued.length
        ? `queued — waiting for ${targets.join(", ")} to come up`
        : `delivering ${pending.length - queued.length}, queued — waiting for ${targets.join(", ")}`;
    return esc(`${head} (retries automatically)`);
  }
  return esc(`delivering… ${pending.length} delivery(ies) in flight`);
}

/** Short human target for a delivery label ("thread", "index",
 *  "tag-reg:abc12345" → "tag shard abc12345"). */
function shortTarget(label: string): string {
  if (label === "thread") return "the thread";
  if (label === "index" || label === "index-notice") return "the index";
  if (label === "user-shard") return "the user shard";
  if (label.startsWith("tag-reg:") || label.startsWith("tag:")) {
    return `tag shard ${label.slice(label.indexOf(":") + 1, label.indexOf(":") + 9)}`;
  }
  return label;
}

export function renderPostCard(
  post: PostV2Client,
  postHex: string,
  isOp: boolean,
  opts: {
    focus?: boolean;
    banned?: boolean;
    backlinks?: Backlink[];
    /** raw tally for this post (R7 — omit on feeds that hold no tally) */
    voteCounts?: { approve: number; disapprove: number };
    /** verified tombstone armor html (placeholder ruling 2026-10-27):
     *  replaces body + image + votes; the card stays in place, its
     *  referenced-by line stays. Only ever passed VERIFIED (the caller
     *  fail-closes unverifiable markers to nothing). */
    tombstone?: string;
  } = {},
): string {
  const b = post.body;
  const author = shortAuthor(b.authorName, b.authorHex);
  // fail-closed media render (main.ts's verifyRenderedMedia pass fills src)
  const img = opts.tombstone
    ? ""
    : b.media
      ? `<img class="post-thumbnail" data-media-key="${b.media.mediaKeyHex}" data-media-hash="${b.media.imageHashHex}" />`
      : "";
  const tomb = opts.tombstone
    ? `<div class="post-content tombstone-body">${opts.tombstone}</div>`
    : opts.banned
      ? `<p class="post-content banned-note">[banned]</p>`
      : `<p class="post-content">${renderContentV2(b.content)}</p>`;
  // NO post-refs chrome line (user, 2026-09-29): refs render exactly where
  // the text carries them (linkifyRefs linkifies >>hex inline, once) — the
  // separate signed-refs line below the body made every explicit ref
  // render TWICE, and was the "auto-appended >>OP" of the original report.
  // sofiechan renders refs inline only. post_refs stay SIGNED wire data;
  // only their separate display is dropped.
  const pending = isPostPending(postHex);
  const chrome = pending ? pendingChrome(postHex) : "";
  // 'Referenced by' block (0021 D4): bottom of the post card, INSIDE the
  // article — sofiechan's h4 backlinks, verified live on /p/5412. Empty
  // string when no posts reference this one (the normal case).
  const backlinksHtml = opts.backlinks?.length ? renderBacklinks(opts.backlinks) : "";
  // Vote line (R7, t_0b4bebe7): raw tally + vote buttons. READ-ONLY
  // math-free display — the numbers ARE the raw approve/disapprove
  // counts (the bayesian scoring on top is a LATER card, user scoping
  // 2026-10-15). data-vote-target carries the full post hex; the
  // buttons are the sofiechan endorse/hide pair (main.ts wires them).
  // t_702c638c UI gate: an identity that has not claimed a name cannot
  // vote (R7.4) — the buttons render DEAD (the `disabled` face lives in
  // styles.css) and the title carries the reason. The rule itself is
  // voteGateWhy() in runtime.ts: one predicate shared with the profile's
  // author pair, never re-derived here. onVoteClick holds the same defense
  // and the contract fails closed — this is the render face.
  // A tombstoned placeholder carries NO vote line: the placeholder
  // replaces body + image + votes only (2026-10-27 ruling).
  const votes = opts.tombstone ? undefined : opts.voteCounts;
  const voteGate = voteGateWhy();
  const voteGateAttrs = voteGate ? " disabled" : "";
  // t_7ea70a42: a board-banned VIEWER sees no vote line at all — hidden,
  // not dead (the directive: "vote controls → hidden for banned sessions").
  // This gate is client-side strictness only: the board ban does not gate
  // votes contract-side (the ban lives in the index; votes ride
  // thread/user-shard envelopes), so this face plus onVoteClick's refuse is
  // the whole stop.
  const viewerBanned = boardBanWhy() !== null;
  const voteHtml = votes && !viewerBanned
    ? `<span class="vote-line" data-vote-target="${postHex}">
        <button class="endorsebtn textbtn hovergreen"${voteGateAttrs} title="${voteGate ?? "approve"}" data-vote="approve" data-vote-target="${postHex}"><span class="vote-icon">${iconApprovePublic()}</span></button>
        <span class="vote-tally" data-vote-tally="${postHex}">${votes.approve > 0 || votes.disapprove > 0 ? `${votes.approve}/${votes.disapprove}` : ""}</span>
        <button class="rejectbtn textbtn hoverred"${voteGateAttrs} title="${voteGate ?? "disapprove"}" data-vote="disapprove" data-vote-target="${postHex}"><span class="vote-icon">${iconRejectPublic()}</span></button>
      </span>`
    : "";
  return `
    <article class="post ${isOp ? "thread-op" : "reply"}${pending ? " delivering" : ""}${opts.tombstone ? " tombstoned" : ""}" data-post-hex="${postHex.slice(0, 8)}">
      <header class="post-header">
        <span class="post-header-left">
          <a class="anonid" data-freenet-no-intercept href="#/u/${escapeHtml(b.authorName ?? "")}" style="background-color: ${chipColor(b.authorHex)}">${escapeHtml(author)}</a>
          <a class="post-number clickable" data-post-hex-link="${postHex}" href="#/p/${postHex.slice(0, 8)}">#${postHex.slice(0, 8)}</a>
          <span class="post-time" title="${isoBasic(b.timestamp)}" data-ts="${tsNum(b.timestamp)}">${relativeTime(b.timestamp)}</span>
          ${chrome}
        </span>
        <span class="post-header-right">${voteHtml}</span>
      </header>
      ${img}
      ${tomb}
      ${backlinksHtml}
    </article>
  `;
}

/** Endorse tick (the sofiechan icon-approve path — mirrors main.ts's
 *  private iconApprove for the v2 card renderer). */
function iconApprovePublic(): string {
  return `<svg class="icon" viewBox="0 0 20 20" aria-hidden="true" focusable="false">
  <path d="M3 10 L8 15 L17 5" stroke="currentColor" stroke-width="3" stroke-linecap="square" stroke-linejoin="square" fill="none"></path>
</svg>`;
}
function iconRejectPublic(): string {
  return `<svg class="icon" viewBox="0 0 20 20" aria-hidden="true" focusable="false">
  <path d="M5 5 L15 15 M15 5 L5 15" stroke="currentColor" stroke-width="3" stroke-linecap="square" fill="none"></path>
</svg>`;
}

// ─── Thread card (homepage / tag page / profile OP) ───────────────────

export function renderCard(
  t: {
    threadIdHex: string;
    title: string;
    tags: string[];
    excerpt: string;
    thumbHex: string | null;
    thumbHashHex?: string | null;
    replyCount: number;
    lastActivity: number;
  },
  previewsHtml = "",
): string {
  const href = `#/p/${t.threadIdHex.slice(0, 8)}`;
  // "posts" wording (user 10-05): an intentional divergence from
  // sofiechan's "N replies" (measured live) — the count covers every
  // post in the thread beyond the OP, which "posts" names better.
  const replyLabel =
    t.replyCount === 0 ? "no posts" : t.replyCount === 1 ? "1 post" : `${t.replyCount} posts`;
  const tagLinks = (t.tags ?? [])
    .map((tg) => `<a class="preview pr-1" data-freenet-no-intercept href="#/t/${tg}">/${tg}/</a>`)
    .join(" ");
  const thumb = t.thumbHex
    ? `<a class="plain thumb-link" data-freenet-no-intercept href="${href}"><img class="indexop" data-media-key="${t.thumbHex}"${
        t.thumbHashHex ? ` data-media-hash="${t.thumbHashHex}"` : ""
      } /></a>`
    : "";
  return `
    <article class="index-entry" data-thread="${t.threadIdHex}">
      ${thumb}
      <a class="linktitle" data-freenet-no-intercept href="${href}">
        <span class="indextitle">${escapeHtml(t.title)}</span><br>
        <span class="preview">${escapeHtml(t.excerpt)}${t.excerpt.length >= 200 ? "..." : ""}</span>
      </a>
      <span class="options line">
        <span class="options-left">posted <span title="${isoBasic(t.lastActivity)}" data-ts="${tsNum(t.lastActivity)}">${relativeTime(t.lastActivity)}</span> with <a class="reply-count-link" data-freenet-no-intercept href="${href}">${replyLabel}</a></span>
        ${tagLinks}
      </span>
      ${previewsHtml}
    </article>
  `;
}

// ─── Page renderers (each: sync from cache; caller kicks the load) ────

export function renderHomeV2(cards: PageData | null, page = 1): string {
  if (!cards || cards.kind !== "home") {
    return `<div class="empty">Loading threads…</div>`;
  }
  const page_slice = cards.cards.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE);
  const html = page_slice
    .map((c) => renderTagCard(c))
    .join("");
  return `<div class="thread-list">${html || (page === 1 ? '<div class="empty">No threads yet. Be the first to post!</div>' : "")}</div>${pagerFreechan(cards.cards.length, page)}`;
}

/**
 * The feed pager (user 10-05, spec refined twice): the word IS the
 * pager — ONE "freechan" rendered `fr-e-e-…-chan`, hyphen-separated,
 * whose e-count equals the page count; each `e` addresses one page.
 * Page 1's `e` is the first: plain text (current page, non-clickable);
 * pages 2..N are links in sequence. 2 pages → `fr-e-chan`; 3 →
 * `fr-e-e-chan`; 25 → 25 e's. The `fr…chan` shell and hyphens are
 * inert text. Google's Gooooooogle read at letter granularity (the
 * o's are the pages), which is what user asked for — the first
 * implementation rendered one full word per page, the second dropped
 * the r and the hyphens. Sits BELOW the feed and (on the homepage)
 * ABOVE the tag bar. NO pager exists on sofiechan: INTENTIONAL
 * divergence, parity-registry row 11. No URL change (user: in-view
 * navigation, not a destination — ADR 0021 untouched); page state is
 * per-view, resets on navigation, refresh/back returns to page 1
 * (accepted). Renders only when >1 page exists (user confirmed: the
 * 1-page `fr-e-chan` never shows, so the single-page spelling is
 * moot). Clicks are delegated in main.ts on [data-pager-page] (no
 * inline handlers).
 */
export function pagerFreechan(totalItems: number, current: number): string {
  const pages = Math.ceil(totalItems / PAGE_SIZE);
  if (pages <= 1) return "";
  const eSpan = (k: number): string =>
    k === current
      ? `<span class="pager-current" data-pager-e="${k}">e</span>`
      : `<a class="plain pager-page" data-freenet-no-intercept data-pager-page="${k}" href="#">e</a>`;
  return `<nav class="feed-pager mb50" data-pager-current="${current}" aria-label="feed pages">fr-${Array.from({ length: pages }, (_, i) => eSpan(i + 1)).join("-")}-chan</nav>`;
}

/**
 * The homepage tag bar (ADR 0026 D2, ported to the v2 data path — the
 * v1 renderTagBar died with the v1 render path at the 0037 cutover).
 * Sofiechan's exact markup (measured live 2026-10-05):
 *   <nav class="mt-1 mb50"> / <a href="/t/x/" title="x (N threads)">x</a> / ... </nav>
 * leading ` / ` before the first link, trailing ` / ` after the last,
 * counts in the title attribute (NOT the link text), links in the
 * global pink. Data: every tag in the admin-curated registry (empty
 * tags render too — the bar is the registry made navigable), count =
 * registered threads carrying the tag (indexState.registry — all
 * threads, not just the homepage window). Order: thread count
 * descending, ties alphabetical (sofiechan's bar order — a DIVERGENCE
 * from ADR 0026 D2's draft, which predated the live-site measurement;
 * parity-registry row added).
 * Rendered ONLY on the homepage (user 10-05), below the feed.
 */
export function renderTagBarV2(
  tags: string[],
  countOf: (tag: string) => number,
): string {
  if (tags.length === 0) return "";
  const sorted = [...tags].sort((a, b) => {
    const d = countOf(b) - countOf(a);
    return d !== 0 ? d : a.localeCompare(b);
  });
  const links = sorted
    .map((t) => {
      const n = countOf(t);
      const label = n === 1 ? "1 thread" : `${n} threads`;
      return `/ <a data-freenet-no-intercept href="#/t/${escapeHtml(t)}" title="${escapeHtml(t)} (${label})">${escapeHtml(t)}</a>`;
    })
    .join("\n    ");
  return `<nav class="mt-1 mb50">\n    ${links}\n    /\n</nav>`;
}

export function renderTagV2(tag: string, data: PageData | null, page = 1): string {
  if (!data || data.kind !== "tag") {
    return `<div class="empty">Loading /${escapeHtml(tag)}/ …</div>`;
  }
  // Honest route verdicts (ADR 0026 D4): the two no-content states get
  // named, static messages instead of an eternal spinner. No node
  // round-trip lies behind 'no-such-tag'; 'awaiting-content' may still
  // resolve (the subscription re-drives on arrival — reload/re-click
  // re-checks).
  if (data.verdict === "no-such-tag") {
    return `<div class="empty">No such tag on this board: /${escapeHtml(tag)}/ — see the tag list on the <a href="#/">front page</a>.</div>`;
  }
  if (data.verdict === "awaiting-content") {
    return `<div class="empty">/${escapeHtml(tag)}/ exists — content hasn't reached your node yet. <a href="#/t/${escapeHtml(tag)}/">Retry</a>.</div>`;
  }
  const page_slice = data.cards.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE);
  // F1 (sofiechan parity, measured 2026-10-02): the `> keywords` grey
  // line sits directly under the tag h1, before the post feed. Text
  // source: descriptor titles + notice previews the tag shard already
  // delivered (client-derived; no wire change). Max 14 words.
  const keywords = keywordsLine(
    data.cards.flatMap((c) => [c.title, c.excerpt, ...(c.replies ?? []).map((r) => r.preview)]),
  );
  const keywordsHtml = keywords ? `<p class="preview mt0 mbh1">${keywords}</p>` : "";
  return `<div class="thread-list">${keywordsHtml}${page_slice
    .map((c) => renderTagCard(c))
    .join("") || `<div class="empty">No threads tagged /${escapeHtml(tag)}/ yet.</div>`}</div>${pagerFreechan(data.cards.length, page)}`;
}

/** Tag-page entry (sofiechan /t/<tag>/ parity, 2026-09-30): the OP card
 *  followed by the thread's reply notices as indented .tabbed rows —
 *  conversation order, oldest first (the profile page's own-thread rule;
 *  sofiechan embeds reply rows inside the article the same way). */
function renderTagCard(c: TagCard): string {
  const replies = (c.replies ?? [])
    .map(
      (r) => `
      <div class="tabbed${r.tombstoned ? " tombstoned-row" : ""}">
        <a class="plain reply-permalink" data-freenet-no-intercept href="#/p/${r.replyPostIdHex.slice(0, 8)}">${escapeHtml(r.preview)}${r.preview.length >= 256 ? "..." : ""}</a>
        <span class="post-time" title="${isoBasic(r.ts)}" data-ts="${tsNum(r.ts)}">${relativeTime(r.ts)}</span>
      </div>`,
    )
    .join("");
  return renderCard(
    {
      threadIdHex: c.threadIdHex,
      title: c.title,
      tags: c.tags,
      excerpt: c.excerpt,
      thumbHex: c.thumbHex,
      thumbHashHex: c.thumbHashHex,
      replyCount: c.replyCount,
      lastActivity: c.lastActivity,
    },
    replies,
  );
}

export function renderUserV2(data: PageData | null, page = 1): string {
  if (!data || data.kind !== "profile") {
    return `<div class="empty">Loading…</div>`;
  }
  if (data.authorHex === null) {
    return `<div class="mt50"><div class="empty">no claim for <strong>${escapeHtml(data.name)}</strong> visible yet — try again shortly.</div></div>`;
  }
  // F1 profile variant (user, 2026-10-02): the `> keywords` grey line
  // under the author heading, fed by the SUBJECT'S OWN post list — the
  // same texts the profile page renders (OP notices' previews + registry
  // titles + the subject's reply previews). INTENTIONAL divergence from
  // sofiechan (whose /u/ pages carry no keywords line — 8 profiles
  // checked, 2026-10-02): user ruled the cloud belongs on author pages
  // too, same shape as tag pages. Same scorer (keywordsLine), same cap.
  const keywords = keywordsLine([
    ...data.ops.flatMap((n) => [n.title ?? "", n.preview]),
    ...data.replies.map((r) => r.preview),
  ]);
  const keywordsHtml = keywords ? `<p class="preview mt0 mbh1">${keywords}</p>` : "";
  // sofiechan /u/<nym> structure (measured off sofiechan.com/u/buryatarcher,
  // repeating DOM unit): top-level <article>s in ONE stream, OP cards first
  // (each: linktitle title, preview excerpt, "posted <ts> ago with N
  // replies"), then reply-GROUP articles — one per thread, header
  // `in thread "<title>":` (a .plain link to the thread), the subject's
  // replies to that thread as indented .tabbed entries, newest-first.
  // Both streams sort by ts DESC (sofiechan's newest-first profile).
  const ops = [...data.ops].sort((a, b) => b.ts - a.ts);
  const ownThreadIds = new Set(data.ops.map((n) => n.threadIdHex));
  // Profile pagination (feed-pager): the flat sofiechan stream is
  // OP cards THEN reply-group articles — paginate over that ONE list
  // (ops.length + reply-group count items), page k = items 20(k-1)..20k.
  // Item builders are closures so only the current page's slice renders.
  const opCardOf = (n: (typeof data.ops)[number]): string => {
      // sofiechan's own-thread rule: the subject's replies to his OWN
      // thread render as tabbed entries under the OP card (conversation
      // order — oldest first, as they sit in the thread), not as a
      // separate "in thread" group.
      const ownReplies = data.replies
        .filter((r) => r.threadIdHex === n.threadIdHex)
        .sort((a, b) => a.ts - b.ts)
        .slice(0, PAGE_SIZE)
        .map(
          (r) => `
        <div class="tabbed">
          <a class="plain reply-permalink" data-freenet-no-intercept href="#/p/${r.replyPostIdHex.slice(0, 8)}">${escapeHtml(r.preview)}${r.preview.length >= 256 ? "..." : ""}</a>
          <span class="post-time" title="${isoBasic(r.ts)}" data-ts="${tsNum(r.ts)}">${relativeTime(r.ts)}</span>
        </div>`,
        )
        .join("");
      return renderCard(
        {
          threadIdHex: n.threadIdHex,
          title: n.title ?? n.preview.slice(0, 60), // registry title; preview fallback while it propagates
          tags: [],
          excerpt: n.preview,
          thumbHex: n.thumbHex ?? null,
          thumbHashHex: n.thumbHashHex ?? null,
          replyCount: n.replyCount,
          lastActivity: n.ts,
        },
        ownReplies,
      );
  };
  // group replies by thread, newest thread-group first, newest reply first.
  // (own-thread replies were already folded under their OP cards above —
  // sofiechan's rule: no "in thread" header for one's own thread.)
  const byThread = new Map<string, typeof data.replies>();
  for (const n of [...data.replies].sort((a, b) => b.ts - a.ts)) {
    if (ownThreadIds.has(n.threadIdHex)) continue;
    const list = byThread.get(n.threadIdHex);
    if (list) list.push(n);
    else byThread.set(n.threadIdHex, [n]);
  }
  const replySectionOf = ([threadIdHex, list]: [string, typeof data.replies]): string => {
      const title = list[0]?.title ?? null;
      const head =
        title !== null
          ? `in thread "${escapeHtml(title)}":`
          : `in thread <a class="linktitle" data-freenet-no-intercept href="#/p/${threadIdHex.slice(0, 8)}">${threadIdHex.slice(0, 8)}</a>:`;
      const items = list
        .slice(0, PAGE_SIZE)
        .map(
          (n) => `
        <div class="tabbed">
          <a class="plain reply-permalink" data-freenet-no-intercept href="#/p/${n.replyPostIdHex.slice(0, 8)}">${escapeHtml(n.preview)}${n.preview.length >= 256 ? "..." : ""}</a>
          <span class="post-time" title="${isoBasic(n.ts)}" data-ts="${tsNum(n.ts)}">${relativeTime(n.ts)}</span>
        </div>`,
        )
        .join("");
      return `<article class="index-entry" data-thread="${threadIdHex}">
        <p><a class="plain" data-freenet-no-intercept href="#/p/${threadIdHex.slice(0, 8)}">${head}</a></p>
        ${items}
      </article>`;
  };
  // No "replies" section header: sofiechan's profile stream is flat —
  // OP cards then reply-group articles, whitespace only (measured off
  // /u/buryatarcher: no interstitial headings at all). The keywords line
  // sits under the author heading (the shell h1), BEFORE the feed —
  // directly under it per the sofiechan tag-page shape (user, 2026-10-02).
  // PAGINATION: one flat item list (OP-card builders then reply-group
  // builders), page k = slice 20(k-1)..20k; the pager labels the total
  // from that list's length.
  const streamItems: (() => string)[] = [
    ...ops.map((n) => () => opCardOf(n)),
    ...[...byThread.entries()].map((e) => () => replySectionOf(e)),
  ];
  const pageItems = streamItems.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE);
  const streamHtml = pageItems.map((build) => build()).join("");
  return `<div class="mt50">${keywordsHtml}${streamHtml}</div>${pagerFreechan(streamItems.length, page)}`;
}

export function renderThreadV2(
  _postHex: string,
  data: PageData | null,
  shard: { state: ThreadShardClient; focusHex: string } | null,
  claimHint = "",
): string {
  if (!data || (data.kind === "thread" && data.threadIdHex === null && !shard)) {
    return `<div class="empty">Post not found — it may still be propagating, or never existed. (0021 D5: re-renders on arrival.)</div>`;
  }
  if (!shard) {
    return `<div class="empty">Loading thread…</div>`;
  }
  const st = shard.state;
  if (!st.op) {
    return `<div class="empty">Post not found.</div>`;
  }
  const opHex = fullHexOfOp(st.op);
  // Placeholder ruling (2026-10-27, supersedes the vanish filters): a
  // tombstoned post — OP or reply — renders AS the signed placeholder in
  // place; it stays in the flow and in every count. Only banned-author
  // replies still vanish (unchanged ban semantics). An unverifiable
  // marker renders NOTHING (fail-closed: neither censor nor leak).
  const tombArmorOf = (hex: string): string | null | undefined => {
    if (!st.tombstoned.has(hex)) return undefined;
    const rec = st.tombstoneRecords.get(hex);
    if (!rec) return null;
    return renderTombstoneRecordArmor(rec);
  };
  const replies = [...st.replies.entries()]
    .sort((a, b) => a[1].body.timestamp - b[1].body.timestamp);
  // Backlinks: ONE derivation per thread render (0021 D4's compute-once
  // rule), consumed by every post card on the page. Same-thread sources
  // come from the signed post_ref blocks, cross-thread from the shard's
  // stored QuoteAttestations. Placeholder ruling: a tombstoned post's
  // referenced-by line STAYS (its slot keeps the line; sources' hovers
  // scrub in previews.ts) — tombstoned TARGETS are no longer deleted
  // here. Banned targets drop (unchanged ban semantics; bans are keyed
  // by author — a ban never touches unrelated posts).
  const backlinkMap = buildBacklinks(st);
  // sofiechan thread-page parity (user, 2026-09-30): the thread's tags sit
  // between the h1 title and the OP post (sofiechan's <nav id="tageditor">)
  // and link to their tag pages. Stylization divergence: we keep the
  // `/<tag>/` slash form used everywhere else (sofiechan renders the bare
  // slug); recorded in sofiechan-ui-parity.md.
  const tags = st.op.body.tags ?? [];
  const tagsNav = tags.length
    ? `<nav id="tageditor" class="my-1 tag-editor">${tags
        .map((t) => `<a class="tag-link" data-freenet-no-intercept href="#/t/${escapeHtml(t)}/">/${escapeHtml(t)}/</a>`)
        .join(" ")}</nav>`
    : "";
  const opTomb = tombArmorOf(opHex);
  const opHtml =
    opTomb === null
      ? `<div class="empty tombstone-unverified" data-post-hex="${opHex.slice(0, 8)}"></div>`
      : renderPostCard(st.op, opHex, true, {
          backlinks: backlinkMap.get(opHex.slice(0, 8)),
          voteCounts: postVoteCounts(st, opHex),
          ...(opTomb !== undefined ? { tombstone: opTomb } : {}),
        });
  const replyHtml2 = replies
    .map(([hex, p]) => {
      const t = tombArmorOf(hex);
      // marker present but unverifiable → renders nothing (fail-closed)
      if (t === null) return "";
      return renderPostCard(p, hex, false, {
        backlinks: backlinkMap.get(hex.slice(0, 8)),
        voteCounts: postVoteCounts(st, hex),
        ...(t !== undefined ? { tombstone: t } : {}),
      });
    })
    .join("");
  // F1 thread-page variant (user, 2026-10-04): the `> keywords` line under
  // the h1 title + tags nav, before the OP card. INTENTIONAL sofiechan
  // divergence (live /p/<id> pages carry no keywords line — measured
  // 2026-10-04 on /p/1058, /p/143, plus user's confirmation). Unlike the
  // tag/profile variants, the thread page holds FULL post bodies — the
  // clipped-preview jank accepted there cannot occur here by construction.
  // Scorer input: OP title + body + every (non-tombstoned, non-banned)
  // reply body — the texts the page renders. Tombstoned posts contribute
  // NOTHING (2026-10-27 ruling) — not even their placeholder line.
  const keywords = keywordsLine([
    ...(opTomb === undefined && st.op.body.title ? [st.op.body.title] : []),
    ...(opTomb === undefined ? [st.op.body.content] : []),
    ...replies
      .filter(([hex]) => !st.tombstoned.has(hex))
      .map(([, p]) => p.body.content),
  ]);
  const keywordsHtml = keywords ? `<p class="preview mt0 mbh1">${keywords}</p>` : "";
  // t_7ea70a42 (user directive 2026-10-27): a board-banned session gets the
  // why-message instead of the reply form — same treatment as the
  // new-thread surface, mirroring the logged-out gate's shape. The claim
  // hint dies with the form: claiming is refused for banned authors anyway.
  const banWhy = boardBanWhy();
  const replyForm = banWhy
    ? `<div class="reply-form"><p class="tag-hint">${escapeHtml(banWhy)}</p></div>`
    : `
    <div class="reply-form">
      ${claimHint}
      <textarea class="post-input" id="reply-text" placeholder="Reply to this thread..."></textarea>
      <input class="image-input" type="file" accept="image/avif" id="reply-image" /><span class="username-feedback" id="reply-image-feedback"></span><button type="button" class="tag-chip-remove image-remove" id="reply-image-remove" style="display:none">× remove</button>
      <button class="submit-btn" id="reply-btn">Post Reply</button>
    </div>
  `;
  return `<div class="thread-page">${keywordsHtml}${tagsNav}${opHtml}${replyHtml2}${replyForm}</div>`;
}

function fullHexOfOp(op: PostV2Client): string {
  // The OP's post id (postV2Id) — recomputed from the decoded body with
  // the same derivation the contract uses (POST_DOMAIN ‖ signing bytes).
  return postV2Id(op);
}

// PageData import kept for typing above
