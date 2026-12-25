/**
 * Freechan UI — boot: the shell's wiring half.
 *
 * `main.ts` is an entry module (styles, `init()`, nothing else). This file owns
 * everything that has to run at load or answer an event: the frame marker, the
 * boot sequence itself (`init`), the delegated event wiring the renderer's
 * markup needs (`attachEventListeners`), the login panel, hash-change cache
 * invalidation, the relative-time refresh tick, and the two route loaders that
 * fetch a page's data and re-render on arrival (`ensureRouteLoaded`,
 * `loadThreadShard`).
 *
 * Rendering lives in `app/render.ts`; routing tables and post-ref resolution in
 * `app/route.ts` (pure parsing — the loaders stay HERE because they need
 * `render`, and importing `render.ts` from `route.ts` would close a cycle).
 * Identity in `app/identity.ts`, compose in `app/compose.ts`, media in
 * `app/media.ts`, previews in `app/previews.ts`, votes in `app/votes.ts`, shared
 * state in `app/state.ts`, DOM/format helpers in `app/dom.ts`. Those modules
 * call back into the shell through `appHooks`; none of them imports this file.
 *
 * Transport: the v2 WebSocket connection in `v2/conn.ts` (one instance per
 * contract, ADR 0034/0037); wire format FlatBuffers on the socket, CBOR for
 * contract state/deltas.
 */

import bs58 from "bs58";
import {
  bootstrap,
  connectV2,
  hooks as v2Hooks,
  pageData,
  cacheKey,
  loadRoute,
  connV2,
  isV2Connected,
  anyDeliveriesPending,
} from "../v2/runtime";
import { boardBootstrap } from "../v2/conn";
import { decodeThreadShardState } from "../v2/states";
import {
  appHooks,
  data,
  drafts,
  ui,
} from "./state";
import {
  bytesToBase64,
  relativeTime,
} from "./dom";
import {
  hasClaimV2,
  loginWithSkeletonKey,
  onClaimNameClick,
  onSetUsernameClick,
  onUsernameInput,
  recordClaimReturn,
} from "./identity";
import {
  onImageFileSelected,
  clearSelectedImage,
} from "./media";
import {
  showLinkPreviewV2,
  hideLinkPreview,
} from "./previews";
import {
  onVoteClick,
  onAuthorVoteClick,
} from "./votes";
import {
  gateThreadPostButton,
  gateReplyButton,
  onTagAddClick,
  onNewThreadClick,
  onReplyClick,
} from "./compose";
import {
  parseRoute,
  type Route,
} from "./route";
import {
  render,
  contentEl,
  setFeedPage,
} from "./render";

// Diagnostic: stamp the window at module load so a later onClose can tell
// whether the iframe/window was recreated (a fresh frame has no marker) —
// i.e. whether the shell reloaded/rotated our frame vs. the socket dying
// in-place. Also record the hash at connect so we can correlate route changes.
declare global {
  interface Window {
    __freechan_frame_marker?: string;
  }
}
function stampFrameMarker(): void {
  if (!window.__freechan_frame_marker) {
    window.__freechan_frame_marker = Math.random().toString(36).slice(2);
  }
  return;
}
stampFrameMarker();
// ─── WP4 v2 view bridges (ADR 0037 D2) ─────────────────────────────────
// Render dispatch: sync from the pageData cache; an async load
// re-renders on arrival. Thread content (shard GET) lives in threadData.

function ensureRouteLoaded(route: Route): void {
  const key = cacheKey(route);
  if (pageData.has(key) || route.view === "new") return;
  // The first render() runs BEFORE connectV2() (init ordering) — a load
  // then can only fail (conn is null), and caching that result would
  // wedge the page on 'Loading…' forever (the cache has no other
  // invalidation). Only load once the data layer is up.
  if (!isV2Connected()) return;
  void loadRoute(route).then((pg) => {
    if (pg) {
      pageData.set(key, pg);
      if (route.view === "thread" && pg.kind === "thread" && pg.threadIdHex) {
        void loadThreadShard(pg.threadIdHex, route.postHex);
      }
    }
    // An unresolved thread page ({thread, threadIdHex: null}) is the same
    // retryable class as a notfound: resolveThread raced the OP's own
    // index registration. Retry both with a bounded backoff.
    const unresolved =
      !pg || (pg.kind === "thread" && !pg.threadIdHex);
    if (unresolved) {
      if (!pg) pageData.set(key, { kind: "notfound" });
      let n = 0;
      const t = setInterval(() => {
        const cur = pageData.get(key);
        const stillUnresolved =
          !cur ||
          cur.kind === "notfound" ||
          (cur.kind === "thread" && !cur.threadIdHex);
        if (!stillUnresolved || ++n > 3) {
          clearInterval(t);
          return;
        }
        void loadRoute(route).then((pg2) => {
          if (pg2 && pg2.kind === "thread" && pg2.threadIdHex) {
            pageData.set(key, pg2);
            if (route.view === "thread") {
              void loadThreadShard(pg2.threadIdHex, route.postHex);
            }
            clearInterval(t);
            render();
          }
        });
      }, 2000);
    }
    render();
  });
}

async function loadThreadShard(threadIdHex: string, focusHex: string): Promise<void> {
  // Born-empty tolerance + bounded re-probe (delivery-order companion):
  // under index-first ordering the shard GET can catch the instance in
  // its 0-byte born state (hosted, body delta not yet applied) — decode
  // throws 'Unexpected end of CBOR data'. Treat as born-empty and
  // re-probe (3 tries, 2s apart, mirroring the notfound backoff in
  // ensureRouteLoaded) so the view self-heals without a reload; the
  // onInstanceUpdate subscription then re-fetches on the body landing.
  const b = bootstrap();
  const { bytes32FromHex } = await import("../v2/wire");
  const { threadShardIdOf } = await import("../v2/conn");
  const id = threadShardIdOf(b, bytes32FromHex(threadIdHex));
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      const bytes = await connV2().getAndSubscribe(id);
      if (bytes.length === 0) throw new Error("born-empty shard (retry)");
      data.threadData.set(threadIdHex, decodeThreadShardState(bytes));
      data.threadDataFocus = focusHex;
      render();
      return;
    } catch (e) {
      console.warn(`[freechan:v2] thread shard load (attempt ${attempt + 1}/3):`, e);
      if (attempt < 2) await new Promise((r) => setTimeout(r, 2000));
    }
  }
  console.warn("[freechan:v2] thread shard load: giving up after 3 attempts (re-enter the page to re-drive)");
}
// ─── Event Listeners ───────────────────────────────────────────────────

function attachEventListeners(route: Route) {
  // Homepage: the thread body (title + preview) is a whole link to the
  // thread view — no separate whole-card click handler needed (matches
  // sofiechan, where only the .linktitle block is the link).

  // Feed pager (feed-pager): delegated on [data-pager-page] —
  // the pager re-renders on every render() so per-element listeners
  // would need re-wiring each time; one delegated listener survives.
  // preventDefault (href="#" is inert chrome), set the page, re-render.
  contentEl?.querySelectorAll<HTMLElement>("[data-pager-page]").forEach((el) => {
    el.addEventListener("click", (e) => {
      e.preventDefault();
      const page = parseInt(el.dataset.pagerPage!, 10);
      if (Number.isFinite(page) && page >= 1) {
        setFeedPage(page);
        render();
        // Land at the top of the new page's feed (a pager click implies
        // "show me the next chunk", not "keep my scroll offset").
        contentEl?.scrollIntoView({ behavior: "instant", block: "start" });
      }
    });
  });

  // New thread form
  if (route.view === "new") {
    // ADR 0038 D1: the claim surface — when the key is unclaimed, the
    // rendered form IS the claim modal; wire its handler and skip the
    // compose listeners entirely.
    if (!hasClaimV2()) {
      document.getElementById("claim-name-btn")?.addEventListener("click", onClaimNameClick);
      document.getElementById("claim-name-input")?.addEventListener("keydown", (e) => {
        if ((e as KeyboardEvent).key === "Enter") void onClaimNameClick();
      });
      return;
    }
    // ADR 0026 D8 + image early-fail: gate Post Thread on title + body +
    // ≥1 tag + (if attached) a valid AVIF image. gateThreadPostButton is
    // hoisted to module scope so the image validation shares the same rule.
    document.getElementById("thread-title")?.addEventListener("input", (e) => {
      drafts.pendingThreadTitle = (e.target as HTMLInputElement).value;
      gateThreadPostButton();
    });
    document.getElementById("thread-text")?.addEventListener("input", (e) => {
      drafts.pendingThreadText = (e.target as HTMLTextAreaElement).value;
      gateThreadPostButton();
    });
    document.getElementById("thread-image")?.addEventListener("change", (e) =>
      onImageFileSelected(e.target as HTMLInputElement, "thread-image-feedback", "post-btn"),
    );
    document.getElementById("thread-image-remove")?.addEventListener("click", () =>
      clearSelectedImage(
        document.getElementById("thread-image") as HTMLInputElement,
        "thread-image-feedback",
        "post-btn",
      ),
    );
    gateThreadPostButton(); // initial state (button starts disabled)
    document.getElementById("post-btn")!.addEventListener("click", onNewThreadClick);
    // ADR 0025 D8: tag selector — add selected tag to the chosen-set chip.
    const tagAddBtn = document.getElementById("thread-tag-add");
    if (tagAddBtn) {
      tagAddBtn.addEventListener("click", onTagAddClick);
    }
    // ADR 0029 D3: "set name" button — validates username without wiping form.
    const setNameBtn = document.getElementById("post-username-set-btn");
    if (setNameBtn) {
      setNameBtn.addEventListener("click", onSetUsernameClick);
    }
    const usernameInput = document.getElementById("post-username");
    if (usernameInput) {
      usernameInput.addEventListener("input", onUsernameInput);
    }
  }

  // Thread view: reply form + clickable post numbers
  if (route.view === "thread") {
    // Reply submit gate: body present + (if attached) valid AVIF image.
    const replyText = document.getElementById("reply-text");
    if (replyText) {
      replyText.addEventListener("input", () => {
        drafts.pendingReplyDraft = (replyText as HTMLTextAreaElement).value;
        gateReplyButton();
      });
    }
    document.getElementById("reply-image")?.addEventListener("change", (e) =>
      onImageFileSelected(e.target as HTMLInputElement, "reply-image-feedback", "reply-btn"),
    );
    document.getElementById("reply-image-remove")?.addEventListener("click", () =>
      clearSelectedImage(
        document.getElementById("reply-image") as HTMLInputElement,
        "reply-image-feedback",
        "reply-btn",
      ),
    );
    gateReplyButton(); // initial state
    const replyBtn = document.getElementById("reply-btn");
    if (replyBtn) {
      replyBtn.addEventListener("click", () => onReplyClick(parseRoute()));
    }
    // ADR 0029 D3: "set name" button on reply form too.
    const setNameBtn = document.getElementById("post-username-set-btn");
    if (setNameBtn) {
      setNameBtn.addEventListener("click", onSetUsernameClick);
    }
    const usernameInput = document.getElementById("post-username");
    if (usernameInput) {
      usernameInput.addEventListener("input", onUsernameInput);
    }
    // Clicking a post's #XXXX inserts >>XXXX into the reply input. The
    // number is a real <a href="#/p/<hex>"> (ADR 0021 D6.1) so hovering
    // shows a shareable URL and right-click -> copy works, but the click
    // itself must NOT navigate — preventDefault, just insert >>XXXX.
    // v2 cards carry data-post-hex-link (the post id hex); read THAT —
    // v1's data-post-num path (numeric post numbers) doesn't exist on v2
    // markup, and parseInt(undefined) produced the >>00000000 bug.
    document.querySelectorAll<HTMLElement>(".post-number.clickable[data-post-hex-link]").forEach((el) => {
      el.addEventListener("click", (e) => {
        e.preventDefault();
        e.stopPropagation();
        const postHex = el.dataset.postHexLink!;
        const replyInput = document.getElementById("reply-text") as HTMLTextAreaElement;
        if (replyInput) {
          replyInput.value += `>>${postHex.slice(0, 8)} `;
          drafts.pendingReplyDraft = replyInput.value; // keep the draft across any render
          replyInput.focus();
        }
      });
    });
  }

  // Vote buttons (t_0b4bebe7, R7): the v2 card's approve/disapprove pair —
  // data-vote = approve|disapprove, data-vote-target = full post hex.
  // Void-rendering is fine: a refresh re-renders with the new tally.
  document.querySelectorAll<HTMLButtonElement>("[data-vote]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const postHex = btn.dataset.voteTarget!;
      const approve = btn.dataset.vote === "approve";
      void onVoteClick(postHex, approve);
    });
  });

  // Author-level vote buttons (t_b7cda3e3, R6/R7): the profile header's
  // approve/disapprove pair — data-author-vote = approve|disapprove,
  // data-author-vote-target = the author's full vk hex. A SEPARATE
  // attribute namespace on purpose: the post-vote handler above reads
  // data-vote-target (a post id) and must never pick these up.
  document.querySelectorAll<HTMLButtonElement>("[data-author-vote]").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      const authorVkHex = btn.dataset.authorVoteTarget;
      if (!authorVkHex) return;
      // The profile subject's name comes from the ROUTE (this pair only
      // renders on a profile page) — never from a DOM attribute: the
      // name is URL-derived and the text escaper does not escape quotes.
      const r = parseRoute();
      void onAuthorVoteClick(
        authorVkHex,
        btn.dataset.authorVote === "approve",
        r.view === "user" ? r.name : "",
      );
    });
  });

  // Hover parent preview (ADR 0021 D3): on mouseenter of any `>>XXXX`
  // `.quoteref` (content refs + backlink refs), show the referenced post's
  // content in a `.link-preview` popup; mouseleave hides it. Global — works
  // in the thread view and on the homepage previews. The threadData shard
  // cache supplies the target's post content (no fetch on hover).
  document.querySelectorAll<HTMLElement>(".quoteref[data-linkid]").forEach((el) => {
    el.addEventListener("mouseenter", () => {
      const id = el.dataset.linkid!;
      showLinkPreviewV2(id, el);
    });
    el.addEventListener("mouseleave", hideLinkPreview);
    // hover-ghost-dismiss: click-side dismissal (same-hash routes don't
    // re-render, so the render-side hide can't fire there).
    el.addEventListener("click", hideLinkPreview);
  });

  // Claim-entry links (ADR 0038 D1 amendment): record the entry point at
  // click time so the claim-success path lands the user by their intent
  // (chip -> home, reply hint -> back to the thread).
  document.querySelectorAll<HTMLAnchorElement>("[data-claim-entry]").forEach((a) => {
    a.addEventListener("click", () => {
      recordClaimReturn(a.dataset.claimEntry!);
    });
  });
  const chipClaim = document.querySelector<HTMLAnchorElement>(".identity-claim-link");
  chipClaim?.addEventListener("click", () => recordClaimReturn("chip"));

  // Image thumbnails: clicking toggles in-place enlargement (sofiechan
  // style — no overlay/lightbox). The OP card is itself clickable to open
  // the thread, so stop propagation to avoid navigating when an image is
  // being toggled.
  document.querySelectorAll<HTMLImageElement>(".post-thumbnail").forEach((img) => {
    img.addEventListener("click", (e) => {
      e.stopPropagation();
      img.classList.toggle("clicked");
    });
  });
}
// ─── Event Handlers ────────────────────────────────────────────────────

// ─── Login panel events ───────────────────────────────────────────────


function attachLoginEvents() {
  const openBtn = document.getElementById("login-btn");
  const panel = document.getElementById("login-panel");
  if (!openBtn || !panel) return;
  openBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    panel.style.display = "block";
  });
  const cancel = document.getElementById("login-cancel");
  if (cancel) {
    cancel.addEventListener("click", () => {
      panel.style.display = "none";
    });
  }
  const submit = document.getElementById("login-submit");
  if (submit) {
    submit.addEventListener("click", async () => {
      const input = document.getElementById("login-input") as HTMLTextAreaElement;
      const ok = await loginWithSkeletonKey(input.value);
      if (ok) panel.style.display = "none";
    });
  }
}


// ─── Initialization ────────────────────────────────────────────────────

// Listen for hash changes to re-render (back/forward navigation)
window.addEventListener("hashchange", () => {
  console.log("[freechan] hashchange ->", window.location.hash,
              "frameMarker:", window.__freechan_frame_marker ?? "MISSING");
  // A stale cache entry for the route we're navigating TO: the user is
  // re-approaching it (perhaps after its data landed). An unresolved
  // thread page (kind thread, threadIdHex null — resolveThread raced the
  // registration) or a notfound both re-resolve on this navigation.
  // Tag and profile re-entries re-probe the same way (EXPLICIT re-entry
  // only — a per-notification drop re-fires a GET on every state change
  // and storms the FIFO chain when a route is wedged; seal 2026-10-02):
  // the cached card lists go stale the moment their instance moves, so
  // every re-visit must re-fetch (tag: new image threads / thumbs;
  // profile: OP thumbs, titles). Live-updates DROPPED (2026-10-08):
  // re-entry re-fetch is now ALSO how a thread page picks up foreign
  // replies and its own outbox-confirmed posts — the walkthrough relied
  // on notifications for that; without them the cached thread page is
  // stale by definition on every re-entry, so thread views drop their
  // cache here too (same explicit-re-entry discipline: nothing re-fires
  // except the navigation itself). Run context: route-key derived.
  // Render-thread cache invalidation on re-entry (see the comment block above).
  const hash = window.location.hash;
  for (const [k, pg] of Array.from(pageData)) {
    if (hash.startsWith("#/p/")) {
      const hex = hash.slice(4, 12);
      if (
        pg.kind === "notfound" ||
        (pg.kind === "thread" && (!pg.threadIdHex || k.includes(hex))) ||
        (pg.kind === "home")
      ) pageData.delete(k);
    } else if (hash.startsWith("#/t/") || hash.startsWith("#/u/")) {
      if (pg.kind === "tag" || pg.kind === "profile" || pg.kind === "home") pageData.delete(k);
    } else if (hash === "#/") {
      if (pg.kind === "notfound" || pg.kind === "thread") pageData.delete(k);
    }
  }
  render();
});

// ─── Relative-time refresh (ADR 0037 close-out, "just now" freeze) ────
//
// Timestamps render via relativeTime() at build time, so a quiet page
// showed "just now" forever until some other event re-rendered it. This
// tick updates ONLY text of spans carrying data-ts=<epoch-seconds> —
// deliberately NOT a re-render():
//   - an innerHTML rebuild wipes data-media-verified markers (every
//     visible image would refetch + re-hash every 30 s),
//   - it re-runs the #/p deep-link scrollIntoView, and
//   - the compose/claim form state lives in the DOM mid-edit.
// Every relativeTime() call site in the v2 renderers and the live v1
// pages stamps its span with data-ts=<epoch-seconds>; the label already
// carries its own "ago" suffix (the t_3cbe81a5 doubling fix removed the
// last data-ts-suffix user — the preview-age spans), but a span MAY
// still carry an EXTRA suffix in data-ts-suffix. Spans without data-ts
// are skipped.
const TIME_TICK_MS = 30_000;
setInterval(() => {
  document.querySelectorAll<HTMLElement>("[data-ts]").forEach((el) => {
    const ts = Number(el.dataset.ts);
    if (!Number.isFinite(ts) || ts <= 0) return;
    const fresh = relativeTime(ts) + (el.dataset.tsSuffix ?? "");
    if (el.textContent !== fresh) el.textContent = fresh;
  });
}, TIME_TICK_MS);

// The shell owns the boot/wiring half: publish it to the extracted modules
// (they call appHooks.* instead of importing this file). `render` is imported
// from `app/render.ts` in the other direction — main -> app is allowed.
appHooks.render = render;
appHooks.gateThreadPost = gateThreadPostButton;
appHooks.gateReply = gateReplyButton;
appHooks.attachEventListeners = attachEventListeners;
appHooks.ensureRouteLoaded = ensureRouteLoaded;

render();
export async function init() {
  try {
    render();
    attachLoginEvents();
    // v2 (0037): the data layer IS the v2 runtime from boot — one WS to
    // the daemon, index/registry subscribed at open, pages load per route.
    v2Hooks.onStateChanged = () => {
      // Index notifications re-render; drop cache entries whose underlying
      // data may have moved:
      //  - notfound entries are retryable (a race with the node's async
      //    processing must not wedge a route permanently — 0038), and
      //  - the HOME cache is stale the moment the index moves (a thread
      //    registered while we were elsewhere must appear without a
      //    reload — this exact gap hid user's new thread from the
      //    homepage while the profile page showed it).
      for (const [key, pg] of pageData) {
        if (pg.kind === "notfound" || pg.kind === "home") pageData.delete(key);
        // A profile cached with authorHex: null is the claim-invisible
        // race (registry GET ran before the claim was readable) — the
        // same retryable class: once ANY state moves (registry or index),
        // the cached "no claim" verdict is stale; drop and re-probe.
        if (pg.kind === "profile" && pg.authorHex === null) pageData.delete(key);
        // Tag verdicts are retryable on ANY state move (ADR 0026 D4):
        // 'awaiting-content' resolves when the shard lands (a tag-shard
        // notification is exactly this hook), and a 'no-such-tag' cached
        // before the index carried the tag must not outlive the index
        // update that adds it. Without this, /t/<tag> stays wedged on
        // the verdict text even after the content arrives.
        if (pg.kind === "tag" && pg.verdict) pageData.delete(key);
      }
      // D-lifecycle: once no outbox entry has unconfirmed deliveries, the
      // "Posted — delivering…" status has done its job — clear it so the
      // page reflects the delivered state (0038 D2: statuses are honest).
      if (ui.statusMsg === "Posted — delivering…" && !anyDeliveriesPending()) {
        ui.statusMsg = "";
      }
      render();
    };
    v2Hooks.onOutboxConfirmed = (threadIdHex) => {
      // Own-delivery self-heal (t_a5ad801e; vote leg t_0b4bebe7): this
      // client's post or vote just merged into its thread shard — the
      // threadData cache is stale by definition. Drop the entry; if THAT
      // thread is the one on screen,
      // re-drive the shard GET so the post renders in place, no
      // navigation. Own-delivery ONLY — others' posts still need
      // navigation (no subscriptions, user ruling 2026-10-08), and the
      // confirm transition fires once per entry, not per re-flush pass.
      data.threadData.delete(threadIdHex);
      const r = parseRoute();
      if (r.view === "thread") {
        const pg = pageData.get(cacheKey(r));
        if (pg && pg.kind === "thread" && pg.threadIdHex === threadIdHex) {
          void loadThreadShard(threadIdHex, r.postHex);
        }
      }
    };
    v2Hooks.onAuthorVoteConfirmed = (authorVkHex) => {
      // Own-delivery self-heal for the author-vote leg (t_b7cda3e3): this
      // client's VoteTarget::Author record merged into that author's
      // user-shard, so every cached profile page of that author is stale
      // by definition. Drop the entry; when THAT profile is the one on
      // screen, re-drive its GET so the header tally rises in place —
      // the thread-vote leg's twin, keyed by vk instead of thread id.
      const r = parseRoute();
      for (const [key, pg] of Array.from(pageData)) {
        if (pg.kind !== "profile" || pg.authorHex !== authorVkHex) continue;
        pageData.delete(key);
        if (r.view === "user" && key === cacheKey(r)) {
          void loadRoute(r).then((fresh) => {
            if (fresh) pageData.set(key, fresh);
            render();
          });
        }
      }
      render();
    };
    v2Hooks.onErr = (msg) => {
      ui.statusMsg = `Connection error: ${msg}`;
      render();
    };
    // A refused delivery is NOT a pending one (t_76104c7c): the board said no,
    // in its own words (name mismatch, ban, malformed op). Before this hook
    // the client could only say "delivering…" and retry for 24 h, because the
    // node's refusal reached it as the same 30 s "Request timeout" a dead node
    // produces. Plain wording, no chrome: one status line naming the reason.
    v2Hooks.onDeliveryFailed = (reason) => {
      ui.statusMsg = `Not posted — the board refused it: ${reason}`;
      render();
    };
    // B7 fix (t_8962a3cc seal, 2026-10-08): a transient drop inside a
    // re-mint cycle self-heals in <1 s, but the "Connection error" banner
    // above had no de-latch — it outlived its own recovery while the dot
    // read connected. Clear it (only if still a connection error) the
    // moment the socket is open again.
    v2Hooks.onConnectionRestored = () => {
      if (ui.statusMsg.startsWith("Connection error:")) {
        ui.statusMsg = "";
        render();
      }
    };
    // B7 (t_73d60cd2): the re-mint budget ran out — live updates are OFF
    // for this page (node subscriber slots exhausted). Degraded-but-honest:
    // say so in the header next to the connection dot instead of the
    // strategy looping silently. A later node-accepted subscribe (node
    // restarted / slots freed) clears the notice via onLiveUpdatesRecovered.
    connectV2();
    // Admission material (ADR 0013 chain verification at login): the v1
    // path populated it from the contract container's Parameters via
    // onContractGet — a channel the v2-only boot never exercises. The v2
    // board bootstrap carries the SAME material (admin_vk_b58 = the
    // master for the dev chain — the admin signs the issuer cert — and
    // genesis_cert = the issuer cert), so seed `admission` from it at
    // boot. Authorized-issuer rotations still ride contract state (v1
    // path) when that channel is live.
    try {
      const b = boardBootstrap();
      data.admission = {
        masterKeyB64: bytesToBase64(bs58.decode(b.admin_vk_b58)),
        genesisIssuerCert: b.genesis_cert,
        authorizedIssuers: [],
      };
      console.log("[freechan] admission material seeded from board bootstrap (master", b.admin_vk_b58.slice(0, 8) + "…)");
    } catch (e) {
      console.warn("[freechan] no board bootstrap — login chain verification unavailable", e);
    }
  } catch (err) {
    console.error("[freechan] Init failed:", err);
    ui.statusMsg = `Init error: ${err}`;
    render();
  }
}
