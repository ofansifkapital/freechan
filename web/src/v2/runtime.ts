// WP4 runtime (ADR 0037): the v2 data layer singleton main.ts wires in
// — one V2Conn, cached decoded page states, async loaders + hooks.
// Replaces the v1 single-contract connect/subscribe/state flow.

import { V2Conn, boardBootstrap, indexId, registryInstanceId, indexTagParamsBytes, registryParamsBytes, fetchIndexWasm, fetchRegistryWasm, fetchThreadWasm, threadShardParamsBytes, type BoardBootstrap } from "./conn";
import { decodeIndexState, decodeRegistryState, type IndexStateClient } from "./states";
import { bytes32FromHex } from "./wire";
import { resolveThread, loadHome, loadTagPage, loadProfile, type PageData } from "./pages";
import type { Route } from "./router";
import type { OutboxEntry } from "./compose";
import { flushOutbox } from "./compose";

export { PAGE_SIZE } from "./pages";
export type { Route } from "./router";
export type { PageData } from "./pages";

let conn: V2Conn | null = null;
let boot: BoardBootstrap | null = null;

declare global {
  /** Node WS port seam (t_13bd2fe4), build belt: web/vite.config.ts defines
   *  the dotted expression `window.__SMOKE_NODE_PORT__` into the BUILT bundle
   *  (SMOKE_NODE_PORT env at build time). Dev serves the value the env way —
   *  import.meta.env.SMOKE_NODE_PORT (resolveNodePort below): a define is
   *  never reliably substituted in dev (measured 2026-10-13, vite ^6). */
  interface Window {
    __SMOKE_NODE_PORT__?: number;
  }
}

/** Node port for the non-same-origin socket branch (dev/throwaway-loop vite
 *  serving, t_13bd2fe4): per-run loops override it via SMOKE_NODE_PORT.
 *  Resolution order: import.meta.env.SMOKE_NODE_PORT (dev AND build —
 *  web/vite.config.ts envPrefix), then the dotted build define, else 7509
 *  (nightly single-runner flow unchanged). tsx/node probes have neither
 *  import.meta.env nor window → 7509. */
const NODE_PORT: number = resolveNodePort();
function resolveNodePort(): number {
  const env = (import.meta as { env?: Partial<ImportMetaEnv> }).env;
  const envPort = Number(env?.SMOKE_NODE_PORT ?? "");
  if (Number.isInteger(envPort) && envPort > 0) return envPort;
  if (typeof window === "undefined") return 7509;
  const defined = window.__SMOKE_NODE_PORT__ ?? NaN;
  if (Number.isInteger(defined) && defined > 0) return defined;
  return 7509;
}

/** Latest decoded index state (homepage registry/tags/thread window). */
export let indexState: IndexStateClient | null = null;
/** name → claimed (registry mirror for the compose gate + profile links) */
export let claims: Map<string, string> = new Map();

/** Page-data cache keyed by route key (main.ts renders from this). */
export const pageData: Map<string, PageData> = new Map();
export function cacheKey(route: Route): string {
  switch (route.view) {
    case "home": return "home";
    case "new": return "new";
    case "tag": return "tag:" + route.tag;
    case "user": return "user:" + route.name;
    case "thread": return "thread:" + route.postHex;
  }
}

/** main.ts hooks (set at init) */
export const hooks = {
  onStateChanged: (): void => {},
  onErr: (_msg: string): void => {},
  /** Own-delivery self-heal seam (t_a5ad801e): fires once when a flush
   *  CONFIRMS the entry's `thread`-label delivery — this client's post
   *  merged into that thread shard, so main.ts drops the stale
   *  threadData cache entry and re-drives the shard GET for the on-screen
   *  thread. Deliberately NOT coupled to onStateChanged (which fires for
   *  many reasons and must stay cheap), and OWN-delivery only — no
   *  notification re-drive for others' posts (live updates stay DROPPED,
   *  user ruling 2026-10-08). */
  onOutboxConfirmed: (_threadIdHex: string): void => {},
  /** Author-vote own-delivery leg (t_b7cda3e3): fires once when a flush
   *  CONFIRMS an entry's `vote-author` delivery — this client's
   *  VoteTarget::Author record merged into that author's user-shard, so
   *  main.ts drops the cached profile page and re-drives its GET (the
   *  in-place author-tally rise, exactly as the thread leg does for
   *  post votes). */
  onAuthorVoteConfirmed: (_authorVkHex: string): void => {},
  /** Contract REFUSAL on a post's delivery (t_76104c7c): fires once when a
   *  delivery TRANSITIONS to `failed` with the node's refusal text in hand —
   *  the board will not take this post (name mismatch, ban, malformed op) and
   *  the user is told why, instead of watching "delivering…" until the 24 h
   *  poison cap. Own-delivery only, like the confirm hooks: it names this
   *  client's own act. */
  onDeliveryFailed: (_reason: string): void => {},
  /** B7 fix (t_8962a3cc seal): fires on every socket (re)open — main.ts
   *  clears the stale "Connection error: …" status banner here. The
   *  banner had no de-latch: a re-mint cycle's transient drop (recovery
   *  < 1 s, subs re-confirmed in ms) left the error text on screen
   *  indefinitely while the dot read connected. */
  onConnectionRestored: (): void => {},
};

export function connectV2(): void {
  const b = boardBootstrap();
  boot = b;
  conn = new V2Conn();
  // Live updates DROPPED (2026-10-08): no update-notification wiring —
  // no subscriptions are held. The per-instance callback registry and the
  // index/registry mirror refresh hooks went with it; pages fetch on
  // navigation. The registry mirror loads ONCE at boot (refreshClaims
  // below) — B3's queued-status and flush fixes are notification-free.
  conn.onNotFound = (instance) => {
    console.warn("[freechan:v2] contract not found:", instance);
  };
  conn.onErr = (msg) => hooks.onErr(msg);
  // Re-render the connection dot on every open/close — pre-login included
  // (no auth dependency: the dot reflects the SOCKET, not the session).
  conn.onConnectionChange = (up) => {
    console.log("[freechan:v2] socket", up ? "open" : "closed");
    if (up) hooks.onConnectionRestored();
    hooks.onStateChanged();
  };
  const wsUrl =
    typeof window !== "undefined" &&
    window.location.pathname.startsWith("/v1/contract/web/")
      ? `${window.location.protocol === "https:" ? "wss:" : "ws:"}//${window.location.host}/v1/contract/command`
      : // t_13bd2fe4: NOT hardcoded anymore — the dev/smoke loop may run the
        // node on a per-run port; runtime.ts's NODE_PORT resolves the dotted
        // define (SMOKE_NODE_PORT env via web/vite.config.ts, default 7509).
        `ws://127.0.0.1:${NODE_PORT}/v1/contract/command`;
  conn.connect(wsUrl);
  // UPDATEs need the key's code hash (freenet-core#4978) — register the
  // two static instances from the bootstrap.
  conn.registerCodeHash(b.index_instance_b58, b.code_hashes.index);
  conn.registerCodeHash(b.registry_instance_b58, b.code_hashes.name_registry);
  // The stdlib's ws.send() throws InvalidStateError ("object not usable")
  // if called while the WebSocket is still CONNECTING — fire the initial
  // loads only once the socket is actually OPEN (the roundtrip script
  // always awaited waitUntilOpen(); the UI never did, so its first
  // index/registry GET raced the handshake and died).
  const c = conn; // narrow for the async continuation (module var loses it)
  bootHosting = c
    .waitUntilOpen()
    .then(async () => {
      // Host the two static instances if this node doesn't hold them
      // (fresh node: the roundtrip PUT them on ITS throwaway node only).
      // putIfMissing probes with a short GET first; a second PUT for a
      // hosted instance wedges the node's op pipeline (see
      // putThreadShard's note) — always through putIfMissing.
      try {
        const iWasm = await fetchIndexWasm();
        await c.putIfMissing(
          b.index_instance_b58, iWasm,
          indexTagParamsBytes(boot as BoardBootstrap, null), new Uint8Array(0),
        );
        await c.putIfMissing(
          b.registry_instance_b58, await fetchRegistryWasm(),
          registryParamsBytes(boot as BoardBootstrap), new Uint8Array(0),
        );
      } catch (e) {
        console.warn("[freechan:v2] static-instance hosting:", e);
      }
      void refreshIndex();
      void refreshClaims();
      // Q2 amendment: re-drive pending deliveries persisted before a
      // reload/tab close (after boot hosting — a restored OP's shard
      // hosting races the same slow cold-instantiate, and restoreOutbox
      // is itself putIfMissing-gated, so ordering vs bootHosting is safe
      // either way; awaiting it first keeps the chain predictable).
      void bootHosting.then(() => restoreOutbox()).catch(() => {});
    })
    .catch((e) => console.warn("[freechan:v2] boot sequence failed:", e));
}

/** Resolves once the boot hosting (index+registry putIfMissing) finished —
 *  successfully or not. Claim/submit paths await this: the registry PUT is
 *  SLOW on a cold node (30-90 s first instantiate) and a claim UPDATE sent
 *  while it is in flight times out against an instance the node does not
 *  host yet. */
let bootHosting: Promise<void> = Promise.resolve();
export async function awaitBootHosting(): Promise<void> {
  if (bootHosting) await bootHosting.catch(() => {});
}

/** Index refresh: homepage + tag composer + thread resolution all read it. */
export async function refreshIndex(): Promise<void> {
  if (!conn || !boot) return;
  try {
    const bytes = await conn.getAndSubscribe(indexId(boot));
    // born-empty state arrives as 0 bytes — an empty board, not an error
    indexState = bytes.length === 0 ? EMPTY_INDEX_STATE : decodeIndexState(bytes);
    hooks.onStateChanged();
  } catch (e) {
    console.warn("[freechan:v2] index load:", e);
  }
}

/** A decoded all-empty IndexState for the born-empty board. */
const EMPTY_INDEX_STATE: IndexStateClient = {
  tags: [],
  banEpoch: 0,
  threads: new Map(),
  notices: new Map(),
  registry: [],
  banSet: new Set(),
  tombstoned: new Set(),
  tombstones: new Map(),
};

export async function refreshClaims(): Promise<void> {
  if (!conn || !boot) return;
  try {
    const bytes = await conn.getAndSubscribe(registryInstanceId(boot));
    claims = bytes.length === 0 ? new Map() : decodeRegistryState(bytes);
    claimsMirrorIsLoaded = true;
    hooks.onStateChanged();
  } catch (e) {
    console.warn("[freechan:v2] registry load:", e);
    // B3 (t_6866e5db, fix candidate c): a boot GET that times out against
    // a still-cold registry rejected BEFORE subscribeOnly ran — without a
    // retry there is no subscription, no future notification, and the
    // reply gate would wait for a mirror-landing that can never signal.
    // Re-drive until the FIRST successful read; afterwards the update
    // notification (onUpdateNotification's registry arm) owns re-reads.
    if (!claimsMirrorIsLoaded) {
      setTimeout(() => void refreshClaims(), 10_000);
    }
  }
}

/** Route-driven page load (async; hooks.onStateChanged re-renders on arrival). */
export async function loadRoute(route: Route): Promise<PageData | null> {
  if (!conn) return null;
  try {
    switch (route.view) {
      case "home": {
        const b = boot!;
        indexState = decodeIndexState(await conn.getAndSubscribe(indexId(b)));
        const pg = await loadHome(conn);
        return pg;
      }
      case "tag": {
        // Honest route verdicts (ADR 0026 D4, user 10-05): the curated
        // registry in indexState answers "does /t/<name> exist?" WITHOUT
        // a node round-trip — in local mode an unhosted shard GET pends
        // the full 30 s (no NotFound), which read as an eternal
        // "Loading /x/ …" (the /garbage UX). Three cases:
        //   not curated → instant 'no-such-tag', no GET fired at all;
        //   curated but slow/unhosted → 6 s race, then
        //     'awaiting-content' (the notification subscription from the
        //     lost race re-drives the page when content lands);
        //   curated and answered → normal page.
        if (!indexState) {
          // index not loaded yet (first navigation before refreshIndex
          // landed): fire the index refresh and show awaiting state —
          // DON'T guess "no such tag" from an empty registry view.
          void refreshIndex();
          return { kind: "tag", tag: route.tag, cards: [], verdict: "awaiting-content" };
        }
        const curated = indexState.tags.includes(route.tag);
        if (!curated) {
          return { kind: "tag", tag: route.tag, cards: [], verdict: "no-such-tag" };
        }
        const tagged = await Promise.race([
          loadTagPage(conn, route.tag),
          new Promise<"timeout">((res) => setTimeout(() => res("timeout"), 6000)),
        ]);
        if (tagged === "timeout") {
          return { kind: "tag", tag: route.tag, cards: [], verdict: "awaiting-content" };
        }
        return tagged;
      }
      case "user":
        return await loadProfile(conn, route.name);
      case "thread": {
        const res = await resolveThread(conn, route.postHex);
        if (!res.threadIdHex) {
          return { kind: "thread", threadIdHex: null, focusHex: route.postHex };
        }
        return { kind: "thread", threadIdHex: res.threadIdHex, focusHex: route.postHex };
      }
      default:
        return null;
    }
  } catch (e) {
    console.warn("[freechan:v2] page load:", e);
    return null;
  }
}

/** main.ts's accessor for the conn module's id helpers.
 *  (Historically a lazy dynamic import with a never-invoked loader —
 *  v2conn() threw 'v2 conn module not loaded yet' on the first post.
 *  runtime.ts statically imports ./conn anyway; return that.) */
export function v2conn(): typeof import("./conn") {
  return connModule;
}
import * as connModule from "./conn";
export function runtimeIndexState(): IndexStateClient | null {
  return indexState;
}

export function runtimeClaims(): Map<string, string> {
  return claims;
}

/**
 * B3 (t_6866e5db, fix candidate c): has the registry mirror completed its
 * boot GET at least once? The claims SET being empty is ambiguous (a
 * board with zero claims is legitimately empty), so mirror-loadedness is
 * tracked separately — set by refreshClaims() whether the state is empty
 * or not, reset while a re-read is in flight.
 */
let claimsMirrorIsLoaded = false;
export function claimsMirrorLoaded(): boolean {
  return claimsMirrorIsLoaded;
}

/**
 * t_702c638c: the v2 thread-page card renderer (render.ts) needs the
 * session's claim state to disable the vote buttons for unclaimed keys
 * (R7.4 — admitted AND claimed; the contract rejects the delta too, so
 * this is UX + defense in depth). main.ts owns the session and render.ts
 * cannot import it, so the renderer reads THIS shared mirror; main.ts
 * refreshes it on every render pass and claim-state change.
 */
export const voteGateMirror: { loggedIn: boolean; claimed: boolean; mirrorLoaded: boolean } = {
  loggedIn: false,
  claimed: false,
  mirrorLoaded: false,
};

/**
 * THE vote gate (t_5545d248, user ruling 2026-10-21): one rule, one place.
 * Returns the why-title for a gated approve/disapprove button, or null when
 * voting is allowed. Both vote surfaces (thread post votes in render.ts, the
 * profile author pair in main.ts) call this — the rule used to be written
 * twice and the copies drifted.
 *
 * Two user states decide it: logged in, and holding a claim (R7.4 — admitted
 * AND claimed; the contract rejects the delta either way, so this is UX plus
 * defense in depth). The third arm exists only because the claims mirror
 * lands a roundtrip after login: a claimed viewer must not be told to claim
 * a name while that read is in flight.
 *
 * The gate is expressed as a DEAD button (see `button.textbtn:disabled` in
 * styles.css) whose title carries the reason; there is deliberately no
 * visible hint line for voting (user 2026-10-21, against the reply gate's
 * ADR 0038 D1 pattern — that ruling is scoped to `Post reply`).
 */
export function voteGateWhy(): string | null {
  if (!voteGateMirror.loggedIn) return "log in to vote";
  if (voteGateMirror.claimed) return null;
  return voteGateMirror.mirrorLoaded ? "claim a name to vote" : "loading registry…";
}

// ─── The board-ban compose gate (t_7ea70a42) ───────────────────────────
//
// user directive (2026-10-27 test machine seal session): when the logged-in
// session's key is BOARD-BANNED — present in the index ban set the client
// already loads at boot (decodeIndexState's banSet) — the compose surfaces
// must not render and no delta may be sent from this client at all. The
// index-side gate stays the real enforcement; this is the client face, and
// it stops refused-draft outbox entries from ever forming (pairing with
// t_9b865da8's terminal-refusal purge). Scope note (recorded for the
// report): the board ban does NOT gate votes contract-side today — votes
// ride thread/user-shard envelopes — so hiding the vote controls here is
// deliberately stricter than the contract layer.

/**
 * Session view of the ban gate, refreshed by app/render.ts's render() pass
 * (same seam as voteGateMirror: the session lives in app/*, which v2/*
 * cannot import).
 */
export const banGateMirror: { authorHex: string | null; displayName: string | null } = {
  authorHex: null,
  displayName: null,
};

/**
 * The pure decision unit (exported for verify_ban_compose_gate.mts, same
 * pattern as entryTerminalRefused): "<name> is banned" when the author key
 * sits in the index ban set, else null. No session → no gate; no index
 * state yet (the pre-first-GET window) → unknown, render fail-open — the
 * send paths close that window with boardBanListLoading().
 */
export function boardBanDecision(
  idx: IndexStateClient | null,
  authorHex: string | null,
  displayName: string | null,
): string | null {
  if (!authorHex || !idx) return null;
  return idx.banSet.has(authorHex)
    ? `${displayName ?? "this key"} is banned`
    : null;
}

/** The render face: the why-message when compose must be blocked. */
export function boardBanWhy(): string | null {
  return boardBanDecision(indexState, banGateMirror.authorHex, banGateMirror.displayName);
}

/**
 * True while a logged-in session waits on the first index GET — the one
 * window where the ban set is unknown. Every SEND path (thread, reply,
 * claim, votes, outbox re-drive) refuses honestly here instead of firing a
 * delta that a banned key could slip through.
 */
export function boardBanListLoading(): boolean {
  return banGateMirror.authorHex !== null && indexState === null;
}

export function connV2(): V2Conn {
  if (!conn) throw new Error("v2 not connected");
  return conn;
}

/** v2 socket liveness (the status dot + submit gates read this). */
export function isV2Connected(): boolean {
  return conn !== null && conn.connected;
}

export function bootstrap(): BoardBootstrap {
  if (!boot) boot = boardBootstrap();
  return boot;
}

// ─── The outbox store (Q2: pending state, retry on reconnect) ─────────
// Per-post delivery checklists; flushed sequentially. On reconnect,
// flushOutbox retries everything unconfirmed.
//
// PERSISTENCE (ADR 0037 Q2 amendment, 2026-09-28): the outbox mirrors to
// localStorage so pending items survive reload AND tab close — the
// deltas are already-signed public records (never the seed/credential,
// which stay JS-memory-only per ADR 0012). Purge on all-confirmed; 24 h
// age cap evicts poison entries (a contract-rejected delta must not
// retry forever); the store key is namespaced by board-bootstrap
// generation so a re-key generation never re-flushes stale deltas.
// t_9b865da8: a SETTLED entry carrying a terminal refusal purges at the
// settling flush, after its ONE refusal surfacing — the contract
// rejected those exact bytes permanently, so retention only re-sent
// refused deltas and re-showed the error on every boot. Refusal
// verdicts (`failed`/`abandoned` + reason) survive a restore verbatim.

const OUTBOX_LS_PREFIX = "freechan:v2:outbox:";
const OUTBOX_MAX_AGE_MS = 24 * 60 * 60 * 1000;

/** savedAt per entry (drives the 24 h poison cap across reloads). */
const outboxSavedAt: Map<string, number> = new Map();

function outboxLsKey(): string {
  // Board-generation namespacing: a re-key mints new bootstrap params →
  // new instance ids; stale-generation entries must never re-flush.
  const b = bootstrap();
  return OUTBOX_LS_PREFIX + b.index_instance_b58;
}

function uint8ToB64(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

function b64ToUint8(s: string): Uint8Array {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

const B64_REVIVER = (_k: string, v: unknown): unknown =>
  v && typeof v === "object" && "__b64" in (v as Record<string, unknown>)
    ? b64ToUint8(String((v as { __b64: string }).__b64))
    : v;

function persistOutbox(): void {
  try {
    const key = outboxLsKey();
    if (outboxes.size === 0) {
      localStorage.removeItem(key);
      return;
    }
    const store: Record<
      string,
      { savedAt: number; threadIdHex?: string; authorVkHex?: string; deliveries: OutboxEntry["deliveries"] }
    > = {};
    for (const [postId, entry] of outboxes) {
      store[postId] = {
        savedAt: outboxSavedAt.get(postId) ?? Date.now(),
        threadIdHex: entry.threadIdHex,
        authorVkHex: entry.authorVkHex,
        deliveries: entry.deliveries,
      };
    }
    localStorage.setItem(
      key,
      JSON.stringify(store, (_k, v) => (v instanceof Uint8Array ? { __b64: uint8ToB64(v) } : v)),
    );
  } catch (e) {
    console.warn("[freechan:v2] outbox save failed:", e);
  }
}

/** Restore the persisted outbox into the map (called once per boot from
 *  restoreOutbox). Exported so the offline gate drives the REAL loader
 *  over persistOutbox-shaped snapshots (verify_outbox_terminal_refusal):
 *  verdict-preserving restore + the settled-refusal purge at load are the
 *  boot-side half of t_9b865da8. */
export function loadStoredOutbox(): void {
  try {
    const raw = localStorage.getItem(outboxLsKey());
    if (!raw) return;
    const store = JSON.parse(raw, B64_REVIVER) as Record<
      string,
      { savedAt?: number; threadIdHex?: string; authorVkHex?: string; deliveries?: OutboxEntry["deliveries"] }
    >;
    const now = Date.now();
    for (const [postId, stored] of Object.entries(store)) {
      if (!stored?.deliveries || !Array.isArray(stored.deliveries)) continue;
      if (typeof stored.savedAt !== "number" || now - stored.savedAt > OUTBOX_MAX_AGE_MS) continue;
      // t_9b865da8: refusal VERDICTS survive restore. `failed` /
      // `abandoned` mean the contract rejected these exact bytes and said
      // why (t_76104c7c) — the reason is part of the record. Collapsing
      // them to `pending` here made every boot re-SEND refused bytes and
      // re-raise the failure hook: the per-boot refusal nag this card
      // removes. `queued` (the cold-instantiate wait) and anything
      // unrecognized stay transient and re-drive as before.
      const deliveries = stored.deliveries
        .filter((d) => d && typeof d.instanceB58 === "string" && d.bytes)
        .map((d) => ({
          label: String(d.label),
          instanceB58: d.instanceB58,
          bytes: d.bytes instanceof Uint8Array ? d.bytes : new Uint8Array(d.bytes as number[]),
          state:
            d.state === "confirmed" || d.state === "failed" || d.state === "abandoned"
              ? d.state
              : ("pending" as const),
          ...(typeof d.reason === "string" && d.reason ? { reason: d.reason } : {}),
        }));
      if (deliveries.length === 0) continue;
      outboxes.set(postId, {
        postId,
        threadIdHex: typeof stored.threadIdHex === "string" ? stored.threadIdHex : undefined,
        authorVkHex: typeof stored.authorVkHex === "string" ? stored.authorVkHex : undefined,
        deliveries,
      });
      outboxSavedAt.set(postId, stored.savedAt);
    }
    // A persisted SETTLED-refused entry is already past its one surfacing:
    // the settling flush purges such entries and persists AFTER the purge,
    // so a snapshot in this shape can only come from an older build (whose
    // own surfacing hook had fired — the refusal was on screen) or from a
    // crash in the instant between surfacing and persist. Either way the
    // user has seen the refusal; restore is not a second surfacing. Drop
    // silently and write the removal back — this is also the migration
    // path for the poison entries the pre-fix build left on the repro
    // board (t_9b865da8).
    let dead = false;
    for (const [postId, entry] of [...outboxes]) {
      if (entryTerminalRefused(entry)) {
        outboxes.delete(postId);
        outboxSavedAt.delete(postId);
        dead = true;
      }
    }
    if (dead) persistOutbox();
  } catch (e) {
    console.warn("[freechan:v2] outbox restore failed:", e);
  }
}

const outboxes: Map<string, OutboxEntry> = new Map();

export function trackOutbox(entry: OutboxEntry): void {
  outboxSavedAt.set(entry.postId, Date.now());
  outboxes.set(entry.postId, entry);
  persistOutbox();
  void flush(entry.postId);
}

export async function flush(postId: string): Promise<void> {
  const entry = outboxes.get(postId);
  if (!entry || !conn) return;
  // t_7ea70a42 (user directive 2026-10-27): a board-banned session sends
  // NOTHING from this client — the outbox re-drive included. Pre-ban
  // pending entries stay parked (never refused while the gate holds, so
  // the t_9b865da8 purge does not fire on them either); the ticks resume
  // the re-drive only if the gate ever lifts (bans are irreversible —
  // admctl has no unban — so in practice the 24 h age cap evicts them).
  if (boardBanWhy()) {
    console.warn("[freechan:v2] flush skipped: session is board-banned");
    return;
  }
  // Own-delivery self-heal seam (t_a5ad801e): capture the `thread`
  // delivery's PRE-flush state so the confirm hook fires on the
  // CONFIRM transition only — re-flush passes over an already-confirmed
  // thread delivery must not re-storm the shard GET.
  const threadD = entry.deliveries.find((d) => d.label === "thread");
  const threadWasConfirmed = threadD?.state === "confirmed";
  // Vote entries (t_0b4bebe7, found by the run-64 walk): a confirmed vote
  // delta makes the cached thread-shard state stale EXACTLY like an
  // own-post confirm — without the refetch the in-place tally never
  // rises (only a re-entry's fresh GET showed it; the 300 s in-place
  // windows failed while every re-entry check passed).
  const voteD = entry.deliveries.find((d) => d.label === "vote");
  const voteWasConfirmed = voteD?.state === "confirmed";
  // Author-vote leg (t_b7cda3e3): same staleness rule for a
  // VoteTarget::Author delta — the target is the author's user-shard, not
  // a thread-shard, so it refreshes the PROFILE surface instead.
  const authorVoteD = entry.deliveries.find((d) => d.label === "vote-author");
  const authorVoteWasConfirmed = authorVoteD?.state === "confirmed";
  // Refusal reporting (t_76104c7c): which deliveries were ALREADY failed, so
  // the user-visible reason fires on the transition only. A refused delivery
  // stays failed across the re-flush ticks (the outbox re-drives everything
  // unconfirmed), and re-raising the same sentence every tick would be the
  // chrome noise the Q2 no-chrome rule exists to avoid.
  const alreadyFailed = new Set(entry.deliveries.filter((d) => d.state === "failed"));
  const res = await flushOutbox(conn, entry);
  const newlyRefused = entry.deliveries.find(
    (d) => d.state === "failed" && !alreadyFailed.has(d) && d.reason,
  );
  // Purge on all-confirmed (Q2 amendment): confirmed = no chrome AND no
  // at-rest residue — the happy path leaves nothing in localStorage.
  // t_9b865da8: a SETTLED-refused entry purges here too — `newlyRefused`
  // above was captured before the purge, so the failure hook still fires
  // below (the board's wording reaches the screen exactly once), and the
  // post-purge persist never writes a refused snapshot to localStorage.
  purgeOutboxEntryIfDone(postId);
  persistOutbox();
  if (res.confirmed > 0) hooks.onStateChanged();
  // The board refused this act: say so once, with its own wording, and let
  // the renderer keep the entry's retry chrome in step (it reads d.reason).
  if (newlyRefused?.reason) hooks.onDeliveryFailed(newlyRefused.reason);
  // The entry's own post OR own vote just merged into its thread shard —
  // the thread view's threadData cache is stale by definition. Own-
  // delivery only: others' posts still need navigation (no subscriptions,
  // user ruling 2026-10-08; this hook is outbox-confirm, client-local).
  // Vote leg: onOutboxConfirmed drops the stale cache and re-drives the
  // shard GET when that thread is on screen — the in-place tally rise.
  const refreshConfirmed =
    (threadD !== undefined && !threadWasConfirmed && threadD.state === "confirmed") ||
    (voteD !== undefined && !voteWasConfirmed && voteD.state === "confirmed");
  if (refreshConfirmed && entry.threadIdHex) {
    hooks.onOutboxConfirmed(entry.threadIdHex);
  }
  if (
    authorVoteD !== undefined &&
    !authorVoteWasConfirmed &&
    authorVoteD.state === "confirmed" &&
    entry.authorVkHex
  ) {
    hooks.onAuthorVoteConfirmed(entry.authorVkHex);
  }
}

/** Is this entry DEAD — settled (nothing left to send or wait for) and
 *  carrying at least one terminal refusal?
 *
 *  `failed`/`abandoned` are verdicts (t_76104c7c): the contract rejected
 *  these exact bytes and will reject them forever (bans are irreversible,
 *  t_2bbe7784; the outbox never rewrites delta bytes), so a settled entry
 *  with a refused leg can never reach the all-confirmed purge. Retaining
 *  it only re-sent refused deltas and re-showed the refusal on every boot
 *  (t_9b865da8).
 *
 *  A pending/queued leg keeps the entry ALIVE: the notice-before-
 *  registration re-relay (0036 D7's liveness model) legitimately refuses
 *  a notice whose registration has not propagated yet, and a later pass
 *  lands it — such an entry is not settled and must never purge here.
 *  This is the shape the board-ban repro actually produced: the thread
 *  leg (sent first, no ban check on the shard) CONFIRMED and the index
 *  legs refused — a settled-mixed entry, dead all the same. */
export function entryTerminalRefused(entry: OutboxEntry): boolean {
  if (entry.deliveries.length === 0) return false;
  const settled = entry.deliveries.every(
    (d) => d.state === "confirmed" || d.state === "failed" || d.state === "abandoned",
  );
  const refused = entry.deliveries.some((d) => d.state === "failed" || d.state === "abandoned");
  return settled && refused;
}

/** The flush-tail purge (Q2 amendment + t_9b865da8): ALL-CONFIRMED
 *  entries purge (delivered = no chrome, no at-rest residue), and so do
 *  SETTLED-REFUSED ones (entryTerminalRefused) — unconfirmable entries
 *  are dropped after their one refusal surfacing. Returns true when the
 *  entry was removed. Exported so the offline gate drives the same
 *  decision unit the flush tail runs (verify_outbox_terminal_refusal). */
export function purgeOutboxEntryIfDone(postId: string): boolean {
  const entry = outboxes.get(postId);
  if (!entry) return false;
  const confirmedAll = entry.deliveries.every((d) => d.state === "confirmed");
  if (!confirmedAll && !entryTerminalRefused(entry)) return false;
  outboxes.delete(postId);
  outboxSavedAt.delete(postId);
  return true;
}

/** Age window (since trackOutbox / restore) in which an entry gets a
 *  FAST re-flush tick instead of the slow one — B3 finding 2 (t_ad1b9956):
 *  a cold-instantiate delivery lands server-side after the flush's own
 *  pass-1 timeout, and the instant its PUT lands the entry should
 *  confirm on the next tick, not wait out a 30 s slow-tick interval.
 *  Entries older than this ride the slow tick (liveness model). */
const YOUNG_ENTRY_MS = 10_000;
/** Fast tick for young entries (ms). */
const YOUNG_FLUSH_MS = 2_000;

/** Should the periodic ticks re-drive this entry at all?
 *
 *  `failed` is a VERDICT, not a wait: since t_76104c7c it means the contract
 *  refused these bytes and said why, and the bytes will not change — a re-send
 *  reproduces the same refusal forever (measured: every 2 s young tick, plus
 *  the 30 s tick, each logging the same contract text). Those deliveries stay
 *  failed with their reason and are re-driven only by the user's retry chip
 *  (`flush()` still attempts them), which is what "manual retry affordance"
 *  always meant. Pending/queued deliveries are re-driven as before: those are
 *  the cold-instantiate waits the ticks exist for.
 *
 *  `abandoned` is never re-driven either (Q2 re-amendment, 2026-10-26): the
 *  entry's thread leg was REFUSED, and the withheld notices must not send —
 *  they are the phantom feed entry waiting to happen. The loader keeps these
 *  verdicts across a reload (t_9b865da8) and a settled-refused entry purges
 *  at load — restore never re-drives refused legs. */
function reDrivable(entry: OutboxEntry): boolean {
  return entry.deliveries.some(
    (d) => d.state !== "confirmed" && d.state !== "failed" && d.state !== "abandoned",
  );
}

// Periodic re-flush: the initial flush runs 3 passes; deliveries that
// failed because a target instance was still instantiating (slow cold
// PUTs land server-side AFTER the client gave up) would otherwise sit
// pending forever until a reload. Re-drive every pending entry on a slow
// timer — liveness model, not urgency: the deltas are idempotent per
// contract merge law. Skips when the socket is down. flush() purges
// confirmed entries and persists the store each pass.
// B3 finding 2 (t_ad1b9956): young entries additionally get a FAST
// tick — cold-board OP fan-out leaves the thread delta pending on the
// entry's first flush; the periodic 30 s tick was the ONLY thing that
// landed it (measured: delivery latency up to 20-90 s). The
// flushOutbox cap now keeps the initial flush short, and this young
// re-drive lands the delta as soon as the cold instantiate answers.
setInterval(() => {
  if (!conn || !conn.connected) return;
  for (const [postId, entry] of outboxes) {
    if (reDrivable(entry)) {
      void flush(postId);
    }
  }
}, 30_000);

// The young tick (fast cadence; cheap because it no-ops once no entry
// is young — a flush pass against confirmed deliveries is skipped, and
// cappedSend skips deliveries whose op is still outstanding on the
// chain, so an overlapping tick can never stack a duplicate op).
setInterval(() => {
  if (!conn || !conn.connected) return;
  const now = Date.now();
  for (const [postId, entry] of outboxes) {
    const born = outboxSavedAt.get(postId);
    if (born === undefined || now - born > YOUNG_ENTRY_MS) continue;
    if (reDrivable(entry)) {
      void flush(postId);
    }
  }
}, YOUNG_FLUSH_MS);

export function outboxFor(postId: string): OutboxEntry | undefined {
  return outboxes.get(postId);
}

/** The pending outbox entries as {postId, threadBodyBytes} — the render
 *  layer's view of the restored outbox (Q2 amendment): a pending OP's
 *  thread delivery bytes decode to the Post so it can render dimmed with
 *  the delivering dot before its shard state lands (or after a reload,
 *  from the restored outbox). Replies (no tag-reg label) also carry their
 *  body bytes. Confirmed-only entries are skipped (no chrome, Q2(2)). */
export function pendingOutboxPosts(): { postId: string; threadBodyBytes: Uint8Array }[] {
  const out: { postId: string; threadBodyBytes: Uint8Array }[] = [];
  for (const entry of outboxes.values()) {
    if (!entry.deliveries.some((d) => d.state !== "confirmed")) continue;
    const threadD = entry.deliveries.find((d) => d.label === "thread");
    if (threadD) out.push({ postId: entry.postId, threadBodyBytes: threadD.bytes });
  }
  return out;
}

export function isPostPending(postId: string): boolean {
  const e = outboxes.get(postId);
  if (!e) return false;
  return e.deliveries.some((d) => d.state !== "confirmed");
}

/** Any outbox entry with unconfirmed deliveries? (drives the honest
 *  "Posted — delivering…" status lifecycle.) */
export function anyDeliveriesPending(): boolean {
  for (const e of outboxes.values()) {
    if (e.deliveries.some((d) => d.state !== "confirmed")) return true;
  }
  return false;
}

/** Restore + re-drive the persisted outbox after a reload / tab re-open
 *  (Q2 amendment). Called once from connectV2's boot sequence, after the
 *  socket is open and BEFORE the first flush pass: repopulate the map
 *  from localStorage, re-host any restored OP's thread-shard instance
 *  (the instance-PUT is caller-side and may never have completed), mark
 *  index-registrations the board already shows as confirmed (cheap
 *  reconciliation; everything else re-sends — idempotent per merge law),
 *  then flush. */
export async function restoreOutbox(): Promise<void> {
  if (!conn || !boot) return;
  loadStoredOutbox();
  if (outboxes.size === 0) return;
  console.log("[freechan:v2] outbox restore:", outboxes.size, "pending entr(ies)");
  for (const entry of outboxes.values()) {
    if (entry.deliveries.every((d) => d.state === "confirmed")) continue;
    // Code-hash gate, restore half (t_17c04a34): the compose-time
    // registrations died with the page — re-register each unconfirmed
    // delivery's hash BEFORE the flush re-drives it, or every leg ships
    // the instance-only key the node rejects ("…got 0 bytes") and the
    // entry retries into the same wall forever.
    registerRestoredCodeHashes(conn, entry, boot);
    // OP entries (they carry the tag-reg deliveries — every thread has
    // >=1 tag per 0025) need their thread-shard instance HOSTED before
    // the body delta re-drives; putIfMissing probes first, so a shard
    // that already exists just costs one 4 s GET. Replies target an
    // existing thread's shard — no hosting duty.
    const isOp = entry.deliveries.some((d) => d.label.startsWith("tag-reg:"));
    const threadD = entry.deliveries.find((d) => d.label === "thread");
    if (isOp && threadD) {
      try {
        await conn.putIfMissing(
          threadD.instanceB58,
          await fetchThreadWasm(),
          threadShardParamsBytes(boot, bytes32FromHex(entry.postId)),
          new Uint8Array(0),
        );
      } catch (e) {
        console.warn("[freechan:v2] outbox restore hosting:", e);
      }
    }
  }
  await reconcileRestoredOutbox();
  for (const [postId, entry] of [...outboxes]) {
    // t_9b865da8: the boot flush re-drives only entries that still have
    // work (pending/queued legs). The loader purges settled-refused
    // entries above; this gate is the second lock on the same promise —
    // flush() would attempt the refused legs again (flushOutbox
    // re-attempts failed legs within a pass) and re-raise the refusal
    // on every boot.
    if (!reDrivable(entry)) continue;
    void flush(postId);
  }
}

/** Restore-path half of the code-hash gate (t_17c04a34): a restored outbox
 *  entry re-drives on a FRESH conn whose codeHashes map holds only the
 *  boot's index/registry — every thread/user-shard/tag/quote/vote UPDATE would
 *  ship the instance-only key the node rejects ("…got 0 bytes"), and the
 *  re-flush ticks would retry into the same wall forever. Re-register
 *  each unconfirmed delivery's code hash from the label taxonomy — the
 *  same derivation the compose path used (index/tag shards: index wasm in
 *  tag mode; user-shard; thread-shard for the body AND the quote
 *  attestation target AND the vote delta). Exported pure so the probe
 *  drives it with a stub conn; confirmed deliveries need no key, skipping
 *  them keeps the restore quiet. */
export function registerRestoredCodeHashes(
  conn: V2Conn,
  entry: OutboxEntry,
  b: BoardBootstrap,
): void {
  for (const d of entry.deliveries) {
    if (d.state === "confirmed") continue;
    let hash: string | undefined;
    if (
      d.label === "index" ||
      d.label === "index-notice" ||
      d.label.startsWith("tag-reg:") ||
      d.label.startsWith("tag:")
    ) {
      hash = b.code_hashes.index;
    } else if (d.label === "user-shard" || d.label === "vote-author") {
      // vote-author (t_b7cda3e3): the author-vote delta lands in that
      // author's USER-shard, so a restored entry re-registers the
      // user_shard hash (without it the re-drive prints "no code hash
      // registered for …" forever — the 2026-10-19 vote-entry finding,
      // same class, different shard).
      hash = b.code_hashes.user_shard;
    } else if (d.label === "thread" || d.label.startsWith("quote:") || d.label === "vote") {
      // vote (t_0b4bebe7): ONE delta to the post's thread-shard — the
      // restored entry re-drives on a fresh conn exactly like a body
      // delta, so it needs the thread_shard hash re-registered too.
      // Missing case (found 2026-10-19): restored vote entries printed
      // "no code hash registered for …" forever.
      hash = b.code_hashes.thread_shard;
    }
    if (hash) conn.registerCodeHash(d.instanceB58, hash);
  }
}

/** Confirm restored index deliveries the board already shows (the ONE-ID
 *  ruling: the OP's post id IS the thread id, so an index registration
 *  for entry.postId is directly checkable against the index state). */
async function reconcileRestoredOutbox(): Promise<void> {
  if (!conn || !boot) return;
  try {
    const bytes = await conn.getAndSubscribe(indexId(boot));
    if (bytes.length === 0) return;
    const st = decodeIndexState(bytes);
    for (const entry of outboxes.values()) {
      if (!st.threads.has(entry.postId)) continue;
      let marked = false;
      for (const d of entry.deliveries) {
        if (d.label === "index" && d.state !== "confirmed") {
          d.state = "confirmed";
          marked = true;
        }
      }
      if (marked) {
        console.log("[freechan:v2] outbox reconcile: index registration already held,", entry.postId.slice(0, 8));
      }
    }
  } catch {
    // probe failed: leave restored entries pending — flush re-sends.
  }
}
