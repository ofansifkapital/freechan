/**
 * The render shell — extracted from `main.ts` (card 5/6 of the split).
 *
 * Everything that turns app state into the served document: the one-off page
 * shell (header, login panel, footer), the in-place chrome updates (pseudonym
 * chip, connection dot, site heading, tab title, status line), the per-route
 * content dispatch into the v2 renderers, and the markup helpers only that
 * dispatch calls (profile heading, new-thread form, claim-name form, username
 * input, author chip, vote icons).
 *
 * NOT here: `v2/render.ts` (the v2 markup layer this module calls into) and
 * the boot/wiring half — `init`, `ensureRouteLoaded`, `loadThreadShard` and
 * `attachEventListeners` stay in `main.ts` for card 6/6. Because `render()`
 * must wire listeners and the page bridges must trigger a route load, those
 * three reach this module through `appHooks` (see `app/state.ts`) rather than
 * by importing `main.ts`, which would close the cycle the split exists to
 * avoid.
 *
 * Dependency direction: `app/*` → `v2/*`, never `app/*` → `main.ts`.
 */

import * as v2render from "../v2/render";
import { boardBootstrap } from "../v2/conn";
import {
  voteGateMirror,
  banGateMirror,
  boardBanWhy,
  isV2Connected,
  claimsMirrorLoaded,
  pageData,
  claims as v2Claims,
  runtimeClaims,
  pendingOutboxPosts,
  voteGateWhy,
} from "../v2/runtime";
import { anonNameFor } from "../v2/gate";
import { decodePendingEnvelopePost, key32Hex } from "../v2/states";
import { bytes32FromHex } from "../v2/wire";
import { appHooks, data, session, ui } from "./state";
import { chipColor, escapeHtml } from "./dom";
import {
  reapplyImageFeedback,
  restoreImageFile,
  verifyRenderedMedia,
} from "./media";
import { hideLinkPreview } from "./previews";
import { hasClaimV2 } from "./identity";
import {
  renderReplyClaimHint,
  reapplyReplyDraft,
  reapplyThreadDraft,
  v2IndexStateRef,
} from "./compose";
import { parseRoute, type Route } from "./route";

// Contract key — injected by Vite define from web/model_code_hash.txt
const CONTRACT_KEY_STR = __MODEL_CONTRACT__;

/** The instance's display name from Parameters (ADR 0023); "freechan" when unset. */
let instanceName = "freechan";

/**
 * Render an author display in sofiechan's .anonid chip style.
 *
 * ADR 0008 Part B / decision 5: display names are stored in contract state,
 * set-once immutable (e.g. "anon_jack.846"). The contract does not carry a
 * display_name field yet (UI-only task — contract untouched), so we render
 * the session identity's assigned name when the author is the logged-in
 * user (ADR 0013: the name is collision-free, assigned by the VPS), and
 * fall back to the short public-key id for everyone else until that field
 * lands. The short id IS the unique per-pseudonym handle today.
 */
function renderPseudonym(author: Uint8Array, name: string): string {
  // ADR 0024 D5: the named chip is a link to the author's profile page.
  // (ADR 0013: every post carries a credential with author_name, so the
  // name is always present — no dead short-id fallback.)
  return `<a href="#/u/${escapeHtml(name)}" class="anonid" data-freenet-no-intercept style="background-color: ${chipColor(author)}">${escapeHtml(name)}</a>`;
}

/**
 * Inline SVG icons copied verbatim from sofiechan.com's icon sprite
 * (viewBox 0 0 20 20, stroke=currentColor so the color is inherited).
 *   icon-approve = the endorse tick
 *   icon-reject  = the hide cross
 * Both are currently non-functional visual buttons waiting to be wired to the
 * vote/hide contract deltas later.
 */
function iconApprove(): string {
  return `<svg class="icon" viewBox="0 0 20 20" aria-hidden="true" focusable="false">
  <path d="M3 10 L8 15 L17 5" stroke="currentColor" stroke-width="3" stroke-linecap="square" stroke-linejoin="square" fill="none"></path>
</svg>`;
}

function iconReject(): string {
  return `<svg class="icon" viewBox="0 0 20 20" aria-hidden="true" focusable="false">
  <path d="M5 5 L15 15 M15 5 L5 15" stroke="currentColor" stroke-width="3" stroke-linecap="square" fill="none"></path>
</svg>`;
}

/** Return a username input HTML for the compose forms (ADR 0029 D3).
 *  Read-only+disabled if the author is already in name_registry. */
function renderUsernameInput(): string {
  if (!session.pubkeyBytes) return "";
  // ADR 0038 D1: the v2 registry mirror is the authority for the claim.
  // A claimed key renders its name read-only (the name is immutable per
  // 0029 — no 'set name' row).
  const hex = Array.from(session.pubkeyBytes).map(b => b.toString(16).padStart(2, "0")).join("");
  const v2Claimed = runtimeClaims().get(hex);
  const registered = v2Claimed !== undefined;
  const name = registered ? escapeHtml(v2Claimed) : escapeHtml(session.sessionName ?? "anon_unknown");
  return registered
    ? `<input class="username-input" type="text" id="post-username" value="${name}" readonly disabled />`
    : `<span class="username-set-row"><input class="username-input" type="text" id="post-username" placeholder="Display name (choose once, [a-z0-9_])" value="${name}" /><button type="button" class="submit-btn username-set-btn" id="post-username-set-btn">set name</button><span class="username-feedback" id="post-username-feedback"></span></span>`;
}

// ─── Feed pagination state (feed-pager) ────────────────────────
// In-view page number per the CURRENT route (user: no URL change — the
// pager is navigation within one view, not a destination; ADR 0021
// untouched). Resets to 1 on any route change; refresh/back returns to
// page 1 (accepted). The pager's clicks are delegated on
// [data-pager-page] — no inline handlers.
let feedPage = 1;
let feedPageRoute = "";

function feedPageFor(routeKey: string): number {
  if (routeKey !== feedPageRoute) {
    feedPageRoute = routeKey;
    feedPage = 1;
  }
  return feedPage;
}

/** The shell's delegated pager click sets the in-view page, then re-renders. */
export function setFeedPage(page: number): void {
  feedPage = page;
}

function renderHomeV2(): string {
  appHooks.ensureRouteLoaded(parseRoute());
  const feed = v2render.renderHomeV2(pageData.get("home") ?? null, feedPageFor("home"));
  // Homepage tag bar (ADR 0026 D2, user 10-05: bottom of the MAIN page
  // only — not tag/profile/thread pages). Data: the v2 index state's
  // curated tags; counts from the full registry descriptors (every
  // registered thread, not just the homepage window). Before the first
  // index load (indexState null) the bar is absent — it appears with
  // the first refreshIndex, no separate request ever fired. The pager
  // (inside `feed`) renders ABOVE the bar, BELOW the threads — the
  // Google position (user 10-05).
  const idx = v2IndexStateRef();
  const bar = idx
    ? v2render.renderTagBarV2(idx.tags, (t) => idx.registry.filter((d) => d.tags.includes(t)).length)
    : "";
  return feed + bar;
}

function renderTagV2(tag: string): string {
  const route: Route = { view: "tag", tag };
  appHooks.ensureRouteLoaded(route);
  return v2render.renderTagV2(tag, pageData.get("tag:" + tag) ?? null, feedPageFor("tag:" + tag));
}

function renderUserV2(name: string): string {
  const route: Route = { view: "user", name };
  appHooks.ensureRouteLoaded(route);
  return v2render.renderUserV2(pageData.get("user:" + name) ?? null, feedPageFor("user:" + name));
}

function renderThreadV2(postHex: string): string {
  const route: Route = { view: "thread", postHex };
  appHooks.ensureRouteLoaded(route);
  const pg = pageData.get("thread:" + postHex) ?? null;
  const td = data.threadData.get(pg?.kind === "thread" && pg.threadIdHex ? pg.threadIdHex : "") ?? null;
  const shard = td && pg?.kind === "thread" ? { state: td, focusHex: postHex } : null;
  // Q2 amendment: a post still pending in the outbox (including one
  // restored from localStorage after a reload) renders its OP dimmed
  // with the delivering dot from the OUTBOX BYTES — the shard GET would
  // 404/not-found-flash until the body delta lands. Only kicks in when
  // the resolved thread's shard has no OP yet (or resolution is still
  // racing); once the shard holds the OP, live state wins and pending
  // chrome comes from isPostPending as before.
  const pend = pendingOpsRender(postHex);
  if (pend) return pend;
  return v2render.renderThreadV2(postHex, pg, shard, renderReplyClaimHint());
}

/** A pending outbox entry whose post (or containing thread) matches this
 * route → render its decoded body as a pending post card (dimmed +
 * "…delivering" dot), replacing the "Post not found / Loading" empty
 * state. Fires for both the poster's own reload (restored outbox) and
 * the normal optimistic window (shard GET racing the body delivery). */
function pendingOpsRender(postHex: string): string | null {
  for (const p of pendingOutboxPosts()) {
    if (p.postId === postHex || postHex.startsWith(p.postId.slice(0, 8))) {
      const decoded = decodePendingEnvelopePost(p.threadBodyBytes);
      if (decoded) {
        const opHtml = v2render.renderPostCard(decoded, p.postId, true);
        return `<div class="thread-page">${opHtml}<div class="empty">Delivering — thread content follows once the board confirms it.</div></div>`;
      }
    }
  }
  return null;
}

// ─── Rendering ─────────────────────────────────────────────────────────

// Rendered once; persistent across navigation so the gateway shell's
// WebSocket bridge (and the connection state) is never torn down by a
// hashchange re-render. Only the inner #content region is rebuilt.
let containerEl: HTMLElement | null = null;
/** The `#content` region — the shell rebuilds only this per render; the event
 *  wiring in `main.ts` reads it too (feed pager delegation), so it is
 *  exported as a live binding. */
export let contentEl: HTMLElement | null = null;

export function render() {
  // t_702c638c: refresh the render-side vote-gate mirror (render.ts's
  // vote line reads it; it cannot import the session from here).
  voteGateMirror.loggedIn = !!session.pubkeyBytes;
  voteGateMirror.claimed = hasClaimV2();
  voteGateMirror.mirrorLoaded = claimsMirrorLoaded();
  // t_7ea70a42: refresh the board-ban gate mirror the same way — the v2
  // thread renderer's reply/vote faces and this module's compose gates read
  // it, and they cannot import the session from here. key32Hex gives the
  // 64-hex author key the index banSet is keyed on.
  banGateMirror.authorHex = session.pubkeyBytes ? key32Hex(session.pubkeyBytes) : null;
  banGateMirror.displayName = session.sessionName
    ?? (session.pubkeyBytes ? anonNameFor(session.pubkeyBytes) : null);
  // hover-ghost-dismiss: every render is a view (re)build — the entry/
  // re-entry of a route replaces the DOM the hovered .quoteref lived in,
  // and a removed element never fires mouseleave, so the popup that was
  // open at click time would otherwise survive as a 'ghost' overlay on
  // the destination view. Navigation of every shape (same-thread, 
  // cross-thread, back/forward) goes through this render.
  hideLinkPreview();
  const app = document.getElementById("app")!;
  const route = parseRoute();

  // v1-era debris check: model_code_hash.txt is a v1 single-contract
  // artifact; the v2 data layer (connectV2 + board bootstrap) doesn't use
  // it. The banner only makes sense when the v2 bootstrap is ALSO absent —
  // a plain DEV_MODE_NO_CONTRACT_HASH is normal in the v2-only flow.
  let contractStatus = "";
  try {
    boardBootstrap();
  } catch (e) {
    contractStatus =
      CONTRACT_KEY_STR === "DEV_MODE_NO_CONTRACT_HASH"
        ? '<div class="status">⚠ No contract key configured. Run fdev publish and set model_code_hash.txt</div>'
        : "";
  }

  // Build the shell once; keep the header (and its connection status) stable.
  if (!containerEl) {
    const html =
      `<header class="header">
          <div class="header-left">
            <a href="#/" class="instance-logo-link" data-freenet-no-intercept title="${escapeHtml(instanceName)}" aria-label="${escapeHtml(instanceName)}">
              <svg id="fc-logo" class="instance-logo" width="40" height="32" viewBox="17 14 764 606" role="img" aria-label="${escapeHtml(instanceName)}">
                <title>${escapeHtml(instanceName)}</title>
              <circle cx="400" cy="180" r="102" fill="none" stroke="#444444" stroke-width="128"/>
              <circle cx="400" cy="180" r="166" fill="none" stroke="#000000" stroke-width="7"/>
              <circle cx="400" cy="180" r="38" fill="none" stroke="#000000" stroke-width="7"/>
              <circle cx="183" cy="454" r="102" fill="none" stroke="#444444" stroke-width="128"/>
              <circle cx="183" cy="454" r="166" fill="none" stroke="#000000" stroke-width="7"/>
              <circle cx="183" cy="454" r="38" fill="none" stroke="#000000" stroke-width="7"/>
              <circle cx="615" cy="454" r="102" fill="none" stroke="#444444" stroke-width="128"/>
              <circle cx="615" cy="454" r="166" fill="none" stroke="#000000" stroke-width="7"/>
              <circle cx="615" cy="454" r="38" fill="none" stroke="#000000" stroke-width="7"/>
            </svg>
            </a>
          </div>
          <div class="header-right">
            <span class="pseudonym" id="pseudonym-chip"></span>
            <span class="status-disconnected" id="conn-status">○ disconnected</span>
                        <a href="#/new" class="new-thread-link" data-freenet-no-intercept>+ new thread</a>
            <a href="#/" class="get-skeletonkey-link" id="get-skeletonkey-link" data-freenet-no-intercept target="_blank" rel="noreferrer noopener">Get SkeletonKey</a>
            <button class="login-btn" id="login-btn" data-freenet-no-intercept>log in</button>
          </div>
        </header>
      <div class="container">
        <div class="login-panel" id="login-panel" style="display:none">
          <div class="login-panel-inner">
            <h3>Log in with your SkeletonKey</h3>
            <p class="login-hint">Paste your <code>-----BEGIN SKELETONKEY-----</code> credential. It stays in memory only — never written to disk, discarded when you close the tab. Only the public part (name + author key + signature) is sent with your posts; the seed never leaves this tab.</p>
            <textarea class="login-input" id="login-input" placeholder="Paste your SkeletonKey here..." rows="8"></textarea>
            <button class="submit-btn" id="login-submit" data-freenet-no-intercept>Verify &amp; Log In</button>
            <button class="login-cancel" id="login-cancel" data-freenet-no-intercept>Cancel</button>
          </div>
        </div>
        <h1 class="site-heading" id="site-heading"></h1>
        <div id="contract-status"></div>
        <div id="message"></div>
        <div id="content"></div>
        <div id="message-bottom"></div>
        <footer class="instance-footer">
          <hr>
          an instance of freechan, free software
        </footer>
      </div>`;
    app.innerHTML = html;
    containerEl = app.querySelector(".container")!;
    contentEl = app.querySelector<HTMLElement>("#content")!;
  }

  // Update the pseudonym chip + connection indicator in place (no teardown).
  const chip = app.querySelector<HTMLElement>("#pseudonym-chip")!;
  const loginBtn = app.querySelector<HTMLElement>("#login-btn")!;
  const skeletonkeyLink = app.querySelector<HTMLElement>("#get-skeletonkey-link")!;
  if (session.sessionName) {
    // Same .anonid chip as posts (colored by author pubkey) for consistency.
    // ADR 0038 D1 amendment: an unclaimed key's chip carries the standalone
    // claim entry — reachable without wanting to start a thread.
    chip.innerHTML = `You are: ${renderPseudonym(session.pubkeyBytes ?? new Uint8Array(32), session.sessionName)}${hasClaimV2() ? "" : ` — <a href="#/new" class="identity-claim-link" data-freenet-no-intercept>no name claimed — claim</a>`}`;
    loginBtn.style.display = "none";
    skeletonkeyLink.style.display = "none";
  } else {
    chip.innerHTML = "";
    loginBtn.style.display = "inline-block";
    skeletonkeyLink.style.display = "inline-block";
  }
  const conn = app.querySelector<HTMLElement>("#conn-status")!;
  conn.textContent = isV2Connected() ? "● connected" : "○ disconnected";
  conn.className = isV2Connected() ? "status-connected" : "status-disconnected";
  // B7 (t_73d60cd2): degraded-but-honest marker next to the dot. Not an
  // error state — reads/renders work; only LIVE UPDATE notifications are
  // unavailable because the node rejects our subscriptions.

  // Site heading: home → linked board name; thread → plain thread title;
  // new → plain form label; user → instance name (the profile's own
  // heading, the author chip, is rendered by the v2 profile renderer per
  // ADR 0024 D6). Only the home view gets the back-to-home link — a thread
  // title is NOT a link to the mainpage (sofiechan parity: the heading is
  // plain text; navigation back to the board uses the SVG logo).
  let headingText = instanceName;
  if (route.view === "thread") {
    // v2: heading comes from the loaded thread page data (async); a
    // placeholder until the shard GET lands.
    const pg = pageData.get("thread:" + route.postHex);
    const td = pg && pg.kind === "thread" && pg.threadIdHex ? data.threadData.get(pg.threadIdHex) : null;
    if (td?.op?.body.title) headingText = td.op.body.title;
  } else if (route.view === "new") {
    headingText = "New Thread";
  } else if (route.view === "tag") {
    headingText = `/${route.tag}/`;
  }
  const headingEl = app.querySelector<HTMLElement>("#site-heading")!;
  if (route.view === "home") {
    headingEl.classList.remove("profile-heading");
    headingEl.innerHTML = `<a href="#/" class="header-link" data-freenet-no-intercept>${escapeHtml(headingText)}</a>`;
  } else if (route.view === "user") {
    // ADR 0024 D6: the profile page's single <h1> is the author's name chip
    // (+ stubbed nym controls), replacing the site-title heading — exactly
    // like sofiechan, whose /u/<handle> h1 is the anonid chip. The instance
    // name is NOT a heading on the profile page (only in the tab title).
    headingEl.classList.add("profile-heading");
    headingEl.innerHTML = renderUserHeading(route.name);
  } else {
    headingEl.classList.remove("profile-heading");
    headingEl.textContent = headingText;
  }
  // Browser tab title (ADR 0023 D5): home names the instance with software
  // attribution ("board name — freechan", never doubled); thread and
  // new views name the instance after the heading; the user profile names
  // the profile subject ("alexham — freechan").
  let tabTitle = headingText;
  if (route.view === "user") tabTitle = `posts by ${route.name}`; // ADR 0024 D5 parity: sofiechan's "posts by <handle>"
  if (route.view === "home") {
    document.title = instanceName === "freechan" ? "freechan" : `${instanceName} — freechan`;
  } else {
    document.title = `${tabTitle} — ${instanceName}`;
  }

  const csEl = app.querySelector<HTMLElement>("#contract-status")!;
  csEl.innerHTML = contractStatus;

  const msgEl = app.querySelector<HTMLElement>("#message")!;
  // t_db3a6ba4: the message div is painted in full every render (it is
  // NOT idempotent-updated — its content is rebuilt from statusMsg on
  // every pass, so it clears correctly when statusMsg falls back to
  // ""). The bottom twin lives below the #content region (thread reply
  // box, new-thread form and claim wrapper alike) and above the footer
  // separator, so a user deep in a long thread sees the status without
  // scrolling up. Both copies are driven by the one status state —
  // identical text, updated and cleared at the same time — and the two
  // paints happen in the same render pass, so no ordering gap exists.
  const statusHtml = ui.statusMsg ? `<div class="status">${escapeHtml(ui.statusMsg)}</div>` : "";
  msgEl.innerHTML = statusHtml;
  const msgBotEl = app.querySelector<HTMLElement>("#message-bottom")!;
  msgBotEl.innerHTML = statusHtml;

  // Render only the content region.
  let contentHtml: string;
  if (route.view === "home") {
    contentHtml = renderHomeV2();
  } else if (route.view === "new") {
    contentHtml = renderNewThread();
  } else if (route.view === "user") {
    contentHtml = renderUserV2(route.name);
  } else if (route.view === "tag") {
    contentHtml = renderTagV2(route.tag);
  } else {
    contentHtml = renderThreadV2(route.postHex);
  }
  contentEl!.innerHTML = contentHtml;

  // Deep-link (ADR 0021 D6): `#/p/<hex>` scrolls the requested post into
  // view once its containing thread has rendered.
  if (route.view === "thread") {
    const target = contentEl!.querySelector(`[data-post-hex="${route.postHex}"]`);
    if (target) target.scrollIntoView({ block: "start" });
  }

  appHooks.attachEventListeners(route);
  // Re-apply any persisted pre-submit image validation message (a render()
  // rebuilds the form DOM, which would otherwise wipe the inline ✓/✗ and the
  // button-gate state).
  reapplyImageFeedback();
  // Restore held attachments into the rebuilt inputs — the feedback map
  // alone would re-show "✓ AVIF" over an input that lost its FileList
  // (browser security: FileList cannot survive a DOM rebuild).
  restoreImageFile("thread-image-feedback");
  restoreImageFile("reply-image-feedback");
  // Re-apply the in-progress reply draft so a render() (state update,
  // reconnect, hashchange) doesn't wipe the user's typed text / >>XXXX.
  reapplyReplyDraft();
  // Same preservation for the new-thread form's title + body (tags/images
  // already survive via chosenTags/pendingImageFeedback).
  reapplyThreadDraft();
  // ADR 0034: verify + display gateway-hosted media (posts carrying
  // media_key). Fire-and-forget: the pass swaps verified object URLs in
  // as fetches complete; 1.0 posts (inline bytes) are untouched.
  void verifyRenderedMedia();
}

/**
 * The profile heading content (ADR 0024 D6): two spans rendered inside the
 * shell's `<h1 id="site-heading">` — a `.left` span holding the author's
 * `.anonid` chip (linked to the profile, colored by pubkey) and a `.right
 * small` span holding the stubbed nym-idle judge pair. Matches sofiechan's
 * `<h1 class="flexspace mb0"><span class="left">chip</span><span
 * class="right small">nym-controls</span></h1>`. No `<h1>` wrapper here —
 * the shell provides it, so the profile page has exactly one heading (the
 * name chip), NOT a separate site-title heading.
 */
function renderUserHeading(name: string): string {
  // Resolve the subject's vk from the v2 claims mirror (registry GET,
  // name → vk hex — refreshed with the index at boot). Falls back to the
  // all-zero key (grey #a0a0a0 chip) only while the claim is invisible.
  // claims is Map<vkHex → name> — scan for the NAME (loadProfile's same
  // lookup; a .get(name) can never hit on a vk-keyed map).
  let vkHex: string | undefined;
  for (const [k, claimedName] of v2Claims) {
    if (claimedName === name) {
      vkHex = k;
      break;
    }
  }
  const pubkey = vkHex ? bytes32FromHex(vkHex) : new Uint8Array(32);
  // ── Author-level vote controls (t_b7cda3e3, R6/R7) ──
  // The PROFILE is where you vote on the AUTHOR as a whole. The post
  // cards on this page deliberately carry NO vote buttons (user direction
  // 2026-10-20: post voting stays in thread view) — so this header pair
  // is the profile's only vote surface. Its own attribute namespace
  // (data-author-vote*) keeps it clear of the post-vote handler, its
  // titles say "author", and the status line names the poster, so the two
  // vote kinds never read as the same act.
  const pg = pageData.get("user:" + name);
  const authorVotes = pg && pg.kind === "profile" ? pg.authorVotes : null;
  // Gate face (t_702c638c defense in depth): the pair renders DEAD, with
  // the reason in its title. voteGateWhy() IS the rule — the same predicate
  // the thread page's post votes use, so the two surfaces cannot drift.
  // A profile whose author key is not visible yet cannot address a
  // user-shard at all: the pair is not rendered (no target, no control,
  // nothing to explain), instead of a dead button that would do nothing.
  const gateTitle = voteGateWhy();
  const gateAttrs = gateTitle ? " disabled" : "";
  // t_7ea70a42: a board-banned VIEWER sees no vote pair at all (hidden,
  // not dead — the directive's wording; the claim gate's dead-face rule is
  // about claim state, the ban is a stronger, session-wide stop).
  const viewerBanned = boardBanWhy() !== null;
  // NOTE: no name attribute here — main.ts's escapeHtml does not escape
  // quotes (text-context escaper), and the route name is URL-derived. The
  // click handler reads the profile subject's name from the ROUTE instead
  // (parseRoute), and the status line escapes it as text on render.
  const tally =
    authorVotes && (authorVotes.approve > 0 || authorVotes.disapprove > 0)
      ? `${authorVotes.approve}/${authorVotes.disapprove}`
      : "";
  // No author key ⇒ the user-shard cannot be addressed ⇒ no pair at all
  // (t_5545d248: a dead control with no target is worse than no control).
  const votePair = vkHex && !viewerBanned
    ? `<span class="right small">
        <span class="judgeable votebuttons nowrap">
          <span class="vote-line author-vote-line" data-author-vote-target="${vkHex}">
            <button class="endorsebtn textbtn hovergreen"${gateAttrs} data-author-vote-target="${vkHex}" data-author-vote="approve" title="${gateTitle ?? "approve this author"}">
              <span class="vote-icon">${iconApprove()}</span>
            </button>
            <span class="vote-tally" data-author-vote-tally="${vkHex}">${tally}</span>
            <button class="rejectbtn textbtn hoverred"${gateAttrs} data-author-vote-target="${vkHex}" data-author-vote="disapprove" title="${gateTitle ?? "disapprove this author"}">
              <span class="vote-icon">${iconReject()}</span>
            </button>
          </span>
        </span>
      </span>`
    : "";
  return `
      <span class="left">
        <a href="#/u/${escapeHtml(name)}" class="anonid nowrap" style="background-color: ${chipColor(pubkey)}">${escapeHtml(name)}</a>
      </span>${votePair}
  `;
}

/**
 * The `#/t/<tag>` view (ADR 0025 D5): a homepage filtered by tag. Renders
 * all OPs carrying the tag, bump-ordered, each with up-to-3 recent replies
 * as `.tabbed` previews (the mainpage rule). A tag with no posts shows the
 * empty state (manual/stale URL only). The heading (the tag name) is set in
 * the shell `<h1 id="site-heading">`.
 */
/**
 * ADR 0038 D1: the dedicated Claim Name surface. An unclaimed key lands
 * here from `+ New thread`. One input, one button; client-side charset/
 * length validation + advisory availability (the registry mirror); the
 * claim files as its own single-delta act; on success the compose form
 * yields into place.
 */
function renderClaimName(): string {
  const suggested = session.pubkeyBytes ? anonNameFor(session.pubkeyBytes) : "";
  return `
    <div class="new-thread-form claim-name-form">
      <h2 class="form-heading">Claim Name</h2>
      <p class="tag-hint">Your key has no registered name yet — pick one before posting.
        First come, first served; immutable once claimed.</p>
      <input class="title-input" type="text" id="claim-name-input" value="${escapeHtml(suggested)}" maxlength="24" />
      <span class="username-feedback" id="claim-name-feedback"></span>
      <button class="submit-btn" id="claim-name-btn">get name</button>
    </div>
  `;
}

function renderNewThread(): string {
  // ADR 0038 D1 is scoped to a LOGGED-IN key: only a key can sign a claim,
  // and only a logged-in session can post at all (ADR 0012's
  // requireIdentity). With no session key there is nothing this page could
  // do for the visitor, so it says so — inheriting the claim copy would be
  // false ("your key" when he loaded no key) and a dead end (fileClaimV2
  // returns false on !sess with no status message, so a typed name does
  // nothing visible). The header's `log in` button is the whole affordance
  // this state needs, and it is already visible; no second button here.
  if (!session.pubkeyBytes) {
    return `
    <div class="new-thread-form">
      <p class="tag-hint">log in to start a thread</p>
    </div>
  `;
  }
  // t_7ea70a42 (user directive 2026-10-27): a BOARD-BANNED session gets the
  // why-message instead of every compose surface — the form, and (below in
  // the order) the claim modal, which the index refuses for banned authors
  // anyway ("author is board-banned", proven live in the seal). The mirror
  // must have landed for the answer to be known; the pre-index window
  // fail-opens here and the submit gates close it.
  const banWhy = boardBanWhy();
  if (banWhy) {
    return `
    <div class="new-thread-form">
      <p class="tag-hint">${escapeHtml(banWhy)}</p>
    </div>
  `;
  }
  // ADR 0038 D1: a LOGGED-IN unclaimed key meets the CLAIM NAME modal first —
  // the dedicated claim surface, not the compose form. The compose
  // form yields into place after a successful claim.
  if (!hasClaimV2()) {
    return renderClaimName();
  }
  // ADR 0025 D8: tag selector constrained to the admin-curated registry.
  // A dropdown (select) of available tags; the user adds them one by one to
  // a chosen-set of chips, up to MAX_TAGS. No free-text typing.
  // Tag source is the V2 index state's curated registry. The `?? []` only
  // covers the pre-index window (the selector renders its empty shape then).
  const tags: string[] = v2IndexStateRef()?.tags ?? [];
  const options = tags
    .map((t) => `<option value="${escapeHtml(t)}">${escapeHtml(t)}</option>`)
    .join("");
  const tagSelector = tags.length > 0 ? `
    <div class="tag-selector">
      <label class="tag-label" for="thread-tag-select">Tags</label>
      <select id="thread-tag-select" class="tag-input">
        <option value="">— select a tag —</option>
        ${options}
      </select>
      <button type="button" class="submit-btn tag-add-btn" id="thread-tag-add">+ add</button>
      <span class="tag-chosen" id="thread-tag-chosen"></span>
      <span class="tag-hint">up to 5 tags, from the registry</span>
    </div>
  ` : `
    <div class="tag-selector tag-selector-empty">
      <label class="tag-label" for="thread-tag-select">Tags</label>
      <span class="tag-hint">No tags configured yet — every thread needs ≥1 tag. Ask the admin to add tags with <code>admctl tag add</code>.</span>
    </div>
  `;
  return `
    <div class="new-thread-form">
      <h2 class="form-heading">New Thread</h2>
      <input class="title-input" type="text" id="thread-title" placeholder="Thread title..." maxlength="256" />
      <textarea class="post-input" id="thread-text" placeholder="Thread body..."></textarea>
      ${renderUsernameInput()}
      ${tagSelector}
      <input class="image-input" type="file" accept="image/avif" id="thread-image" /><span class="username-feedback" id="thread-image-feedback"></span><button type="button" class="tag-chip-remove image-remove" id="thread-image-remove" style="display:none">× remove</button>
      <button class="submit-btn" id="post-btn" disabled>Post Thread</button>
    </div>
  `;
}
