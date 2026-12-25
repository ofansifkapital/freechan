// WP4 connection layer (ADR 0037 D1): one WebSocket, many contracts.
//
// v1 was single-contract with a build-time key. v2 addresses per-thread
// shards, per-tag shards, the index, the name-registry, and per-author
// user-shards — instance ids derived client-side (instanceId =
// BLAKE3(CodeHash(wasm) ‖ params); the stdlib generate_id formula,
// already shipped in main.ts's media path).
//
// RESPONSE CORRELATION (stdlib ^0.4.0, commit 112a06e / #94): the library
// matches host responses to requests BY CONTRACT KEY — the 0.2.0 FIFO
// pairing bug (a GET for one contract could resolve with another's state;
// report 009 §7.1 reproduced the theft live) is gone upstream. READS NO
// LONGER SERIALIZE: concurrent GETs for different contracts are safe on
// one socket, each in its own lane.
//
// WHAT STILL SERIALIZES, and why (report 009 §5.2's residual): the wire
// carries no request id, so TWO CONCURRENT REQUESTS FOR THE SAME CONTRACT
// are indistinguishable — one answer settles every same-key request, and
// for PUTs that means the second caller can be told its put succeeded
// when the FIRST one's did. Writes therefore still go through the promise
// chain (writeWrite serialization): the outbox fan-out's per-delivery
// awaits order them anyway (ADR 0037 D3, posting stays serial by design —
// the chain is belt), and the chain keeps same-key writes strictly
// ordered (suspenders). The same-key invariant is pinned by a permanent
// test (probe_correlation.mts family) per report 009 §11 rider 1.
//
// SUBSCRIBES are fire-and-forget: subscribe() now resolves on the host's
// SubscribeResponse — but the node (freenet-core 0.2.141, Rust stdlib
// 0.12.1) serializes that response as a PutResponse stand-in ("SubscribeResponse
// FBS type not yet in generated code"), so an awaited subscribe would pend
// the full 30 s EVERY time. Never await subscribe(); wire .catch to onErr.
//
// B7 SUBSCRIBER-SLOT RECONNECT STRATEGY (user ruling 10-04: client-side
// only; NO node-side change, the 256-slot limit stays upstream's). The
// detectability verdict from the rung-1/2 probe (t_057761c6) governs the
// whole design:
//
//   An upstream stdlib bug (ClientError::into_fbs_bytes stamps the error
//   frame with union type Ok) makes the TS client SILENTLY DROP a
//   limit-rejected subscribe — onErr never fires, onSubscribeResponse
//   never fires with subscribed:false. The pending promise pends the full
//   30 s REQUEST_TIMEOUT_MS and rejects with "Request timeout". So the
//   client cannot READ "subscriber limit reached"; it can only INFER it:
//   on this node every ACCEPTED subscribe is answered synchronously by the
//   PutResponse stand-in (promise settles in milliseconds — verified:
//   300-socket fills, accepted controls settle <1 s, rejected ones at
//   30 s verbatim), so a subscribe that does NOT settle quickly is the
//   limit-exhaustion suspect. We therefore time the subscribe: fast
//   settle = confirmed, slow (30 s) settle on a FIRST-time subscription
//   = suspect → bounded re-mint (fresh socket ⇒ fresh node-side ClientId,
//   since the client id is minted per WS connection node-side and there
//   is no client-side minting to patch). Timeout on an ALREADY-CONFIRMED
//   subscription is the benign churn shape (re-subscribe raced a prior
//   registration) and never re-mints. Defensive regex (defensive against
//   a future stdlib fix that stamps Error correctly): any rejection whose
//   message matches /subscriber limit|limit.*reach|too many subscriber/i
//   is ALSO treated as exhaustion — both worlds covered.
//
//   Minting pressure is reduced by the DISCONNECT-ON-UNLOAD hook (this
//   class): the stdlib never sends ClientRequest::Disconnect today, so
//   every dead page WS held its slots until the node restarted. We send
//   it on pagehide, which triggers the node's slot cleanup for this
//   connection even with one fresh id per load — one browsing session
//   burns bounded slots, not unbounded ones. A sessionStorage id is NOT
//   reused: a new page cannot adopt the old page's WebSocket, and a
//   node-side id without its socket is worthless — the honest client-side
//   shape is disconnect-old + bounded-retry-new, documented here rather
//   than a fake id "reuse".

import {
  FreenetWsApi,
  ContractKey,
  GetRequest,
  UpdateRequest,
  UpdateData,
  UpdateDataType,
  DeltaUpdate,
  PutRequest,
  ContractContainer,
  WasmContractV1,
  type ResponseHandler,
  type HostError,
  type GetResponse,
  type UpdateNotification,
} from "@freenetorg/freenet-stdlib";
import { RelatedContractsT } from "@freenetorg/freenet-stdlib/client-request";
import {
  ContractCodeT,
  ContractType,
} from "@freenetorg/freenet-stdlib/common";
import { encode as cborEncode } from "cbor-x";
import bs58 from "bs58";
import { blake3 } from "@noble/hashes/blake3.js";
import { instanceId, b58encode, type Bytes32 } from "./wire";
import { decodeRefusalFrame, settlesUpdate } from "./refusal-frame";

// ─── Board bootstrap (build-time constants; cargo make web-params) ────

export interface BoardBootstrap {
  admin_vk_b58: string;
  genesis_cert: { body: string; signature_b64: string };
  board_tag: string;
  code_hashes: {
    thread_shard: string;
    index: string;
    name_registry: string;
    user_shard: string;
  };
  index_instance_b58: string;
  registry_instance_b58: string;
}

// Board bootstrap: a plain JSON import — vite inlines it at build AND
// dev-transform time, tsx resolves it natively. (The earlier define-based
// injection broke twice: vite's define never replaced the identifier inside
// a `typeof` guard in dev, so the UI booted with "params missing" while
// every tsx roundtrip — which injects its own global — passed.)
import boardJson from "../../board_params.json";

let cachedBootstrap: BoardBootstrap | null = null;
export function boardBootstrap(): BoardBootstrap {
  if (!cachedBootstrap) {
    // tsx scripts may override the board file via the __BOOTSTRAP_JSON__
    // global (probe tooling pointing at a different board); the static
    // import is the default channel.
    const overridden = (globalThis as unknown as Record<string, unknown>)
      .__BOOTSTRAP_JSON__ as string | undefined;
    if (overridden) {
      cachedBootstrap = JSON.parse(overridden) as BoardBootstrap;
    } else {
      cachedBootstrap = boardJson as BoardBootstrap;
    }
  }
  return cachedBootstrap;
}

// ─── Per-kind params (CBOR field order = Rust declaration order) ──────

/** IndexParams (defs.rs:53): tag omitted ⇒ index mode. */
export function indexTagParamsBytes(
  b: BoardBootstrap,
  tag: string | null,
): Uint8Array {
  const o: Record<string, unknown> = {
    admin_pubkey: Array.from(b58decode(b.admin_vk_b58)),
    genesis_issuer_cert: b.genesis_cert,
    board_tag: b.board_tag,
  };
  if (tag !== null) o.tag = tag; // Option → absent when None
  return cborBytes(o);
}

export function registryParamsBytes(b: BoardBootstrap): Uint8Array {
  return cborBytes({
    admin_pubkey: Array.from(b58decode(b.admin_vk_b58)),
    genesis_issuer_cert: b.genesis_cert,
    board_tag: b.board_tag,
  });
}

export function userShardParamsBytes(
  b: BoardBootstrap,
  authorVk: Bytes32,
): Uint8Array {
  // t_0b4bebe7: the R7 author-vote family rides in this shard, and R1
  // admission needs the genesis cert + admin key — same inputs as the
  // thread-shard params. (Old params decode via serde defaults; the
  // re-key before key minting picks these up.)
  return cborBytes({
    author_vk: Array.from(authorVk),
    board_tag: b.board_tag,
    genesis_issuer_cert: b.genesis_cert,
    admin_pubkey: Array.from(b58decode(b.admin_vk_b58)),
    // t_702c638c: the vote claim gate — the shard verifies voter claims
    // against the board's registry. REQUIRED for vote admission (fail
    // closed): params without it admit no votes.
    name_registry: Array.from(b58decode(b.registry_instance_b58)),
  });
}

export function threadShardParamsBytes(
  b: BoardBootstrap,
  threadId: Bytes32,
  registryInstance?: Bytes32 | null,
): Uint8Array {
  // t_702c638c: registry-bound by DEFAULT — an omitted instance resolves
  // to the bootstrap's registry (new generations publish name-bound
  // shards; the same related state carries WP3 name binding AND the vote
  // claim gate). An explicit null stays Literal-None, only for legacy
  // probes that re-derive pre-gate instance ids.
  const registry =
    registryInstance === undefined
      ? Array.from(b58decode(b.registry_instance_b58))
      : registryInstance === null
        ? null
        : Array.from(registryInstance);
  const o: Record<string, unknown> = {
    admin_pubkey: Array.from(b58decode(b.admin_vk_b58)),
    genesis_issuer_cert: b.genesis_cert,
    thread_id: Array.from(threadId),
    board_tag: b.board_tag,
  };
  if (registry) o.name_registry = registry;
  return cborBytes(o);
}

function cborBytes(v: unknown): Uint8Array {
  return new Uint8Array(cborEncode(v));
}

// ─── Derived instance ids (base58; the WS layer's addressing) ─────────

export function indexId(b: BoardBootstrap): string {
  return b.index_instance_b58;
}
export function registryInstanceId(b: BoardBootstrap): string {
  return b.registry_instance_b58;
}
/** Tag-shard: same index wasm, tag-mode params (0036 D3). */
export function tagInstanceId(b: BoardBootstrap, tag: string): string {
  return b58encode(instanceId(b.code_hashes.index, indexTagParamsBytes(b, tag)));
}
export function userShardIdOf(b: BoardBootstrap, authorVk: Bytes32): string {
  return b58encode(instanceId(b.code_hashes.user_shard, userShardParamsBytes(b, authorVk)));
}
export function threadShardIdOf(
  b: BoardBootstrap,
  threadId: Bytes32,
  registryInstance?: Bytes32 | null,
): string {
  const params = threadShardParamsBytes(b, threadId, registryInstance);
  return b58encode(instanceId(b.code_hashes.thread_shard, params));
}

/** The 32-byte instance id behind a base58 instance address (t_702c638c:
 *  deep-link resolution derives registry-bound shard ids — the params
 *  binding the bootstrap carries). */
export function bytes32FromB58(s: string): Bytes32 {
  return b58decode(s) as Bytes32;
}

function b58decode(s: string): Uint8Array {
  const out = bs58.decode(s);
  if (out.length !== 32) throw new Error(`bad base58 (32 bytes expected): ${s}`);
  return out;
}

/**
 * The UPDATE key (freenet-core#4978): instance id + 32-byte contract code
 * hash. An UPDATE addressed by instance id alone — fromInstanceId's
 * shape — carries an EMPTY code vector and the node rejects it with
 * "ContractKey.code must be the 32-byte contract code hash; got 0 bytes"
 * (t_17c04a34, user test machine console 2026-10-12: every cross-thread quote
 * attestation leg died on exactly that). The code hash is NOT derivable
 * from the instance id (instanceId = BLAKE3(code_hash ‖ params) is
 * one-way), so a missing registration is a caller bug: refuse loudly
 * here instead of shipping a key the node must reject. Exported pure so
 * probes (verify_quote_attest_key.mts) can assert the exact wire key
 * shape without a socket.
 */
export function buildUpdateKey(
  instanceB58: string,
  codeHashB58: string | undefined,
): ContractKey {
  if (!codeHashB58) {
    throw new Error(
      `no code hash registered for ${instanceB58.slice(0, 8)} — registerCodeHash() before the UPDATE ` +
        `(freenet-core#4978: the node rejects instance-only keys, "ContractKey.code … got 0 bytes")`,
    );
  }
  return new ContractKey(b58decode(instanceB58), b58decode(codeHashB58));
}

// ─── WS client: one main socket (+ one probe socket for exists-checks) ──
//
// stdlib ^0.4.0 correlates responses BY CONTRACT KEY (112a06e/#94), so
// concurrent GETs for different contracts are safe on ONE socket — the
// 0.2.0 FIFO-pairing bug that forced full serialization is gone (report
// 009 §7.1: reproduced live on 0.2.0, gone on 0.4.0, same socket/sequence).
//
// MAIN socket: everything. Reads issue DIRECTLY (no chain) — a 30 s pend
// on an unhosted read now jams only its own lane. Writes (PUT/UPDATE)
// still go through the promise chain: the outbox fan-out's own awaits
// order deliveries (ADR 0037 D3 — posting stays serial BY DESIGN), and
// the chain additionally keeps concurrent same-key writes strictly
// ordered against the residual same-key ambiguity (one answer settles
// every same-key request; for puts that mis-reports success — report 009
// §5.2). Subscribes are fire-and-forget (node 0.2.141 fakes the
// SubscribeResponse type — an await would pend 30 s every time).
//
// PROBE socket: exists-check GETs (putIfMissing's 4 s probe) run on ONE
// dedicated socket, not the main one. Rationale (kept from the B3 fix):
// a probe's pend is EXPECTED to burn its full 30 s locally, and keeping
// those pends off the main socket keeps the console shape and the
// 4 s-race semantics exactly as verified in reports 007/008-era runs.
// The 0.2.0-era POOL (6 sockets, busy-flags, exhaustion edge case) is
// GONE: correlation makes concurrent probes for DIFFERENT instances safe
// on one socket; concurrent probes for the SAME instance resolve
// together (benign for a read — same contract, same answer). One socket
// also cuts the per-page client-id churn that fed B7.
// The probe GET carries no subscribe flag, so the probe socket holds no
// subscriptions; the connection dot stays bound to the MAIN socket only.

/** ─── Per-contract send pacing (t_cc9b1205) ──────────────────────────────
 *  Minimum spacing between sends to the SAME contract instance, in ms.
 *  200 is calibrated: strictly above the node's request-class
 *  min_interval_ms = 100 budget, and the paced-rerun A/B (t_d7308a25)
 *  measured ZERO limiter rejections at that cadence. */
export const SEND_PACE_MS = 200;

/** Harness mirror for the pacing value. The app NEVER sets the global —
 *  the browser always paces at SEND_PACE_MS. The test harnesses
 *  (2node_driver.mts, live_roundtrip.mts) set __FREECHAN_PACE_MS__ from
 *  F2N_PACE_MS so the 2-node sim's regression A/B stays meaningful on the
 *  FIXED tree: 0 = machine-speed control leg (reproduces the routed
 *  drop — the bug), 200 = paced leg (the fix). Lazy read per send, so
 *  the harness may set it any time before the first sendDelta. */
export function sendPaceMs(): number {
  const g = (globalThis as { __FREECHAN_PACE_MS__?: unknown }).__FREECHAN_PACE_MS__;
  return typeof g === "number" && Number.isFinite(g) && g >= 0 ? g : SEND_PACE_MS;
}

/** Milliseconds a send to an instance must still wait when the previous
 *  send to the SAME instance happened at `lastAt` (epoch ms; pass
 *  -Infinity for "never sent"). Pure — exported for the offline gate
 *  (web/scripts/verify_send_pace.mts). */
export function paceGapMs(lastAt: number, now: number, paceMs: number): number {
  const wait = paceMs - (now - lastAt);
  return wait > 0 ? wait : 0;
}

export class V2Conn {
  private wsApi: FreenetWsApi | null = null;
  /** WRITE-ORDER chain (posting serial per ADR 0037 D3 + same-key put
   *  ordering, report 009 §5.2/§11). Reads do NOT pass through this. */
  private chain: Promise<unknown> = Promise.resolve();
  private wsUrl: string = "ws://127.0.0.1:7509/v1/contract/command";
  /**
   * The ONE probe socket (report 009 §6.2): exists-check GETs only.
   * Under 0.4.0 correlation, concurrent probes for different instances
   * are safe here; a same-instance pair resolves together (benign read).
   * Replaces the 0.2.0-era 6-socket pool whose busy-flags and
   * exhaustion edge case existed only to dodge FIFO mis-pairing.
   * Lazily opened on the first probe.
   */
  private probeApi: FreenetWsApi | null = null;
  private probeOpened: Promise<void> = Promise.resolve();
  private probeInFlight = 0;
  /** Defensive burst bound (never expected to trip under correlation). */
  private static PROBE_INFLIGHT_MAX = 6;
  connected = false;
  /** Notified on every socket open/close — the UI re-renders the dot off this. */
  onConnectionChange: (connected: boolean) => void = () => {};

  onUpdateNotification: (instanceB58: string) => void = () => {};
  onNotFound: (instanceB58: string) => void = () => {};
  onErr: (msg: string) => void = () => {};

  connect(wsUrl: string): void {
    this.wsUrl = wsUrl;
    const handler: ResponseHandler = {
      onContractPut: () => {},
      onContractGet: () => {},
      onContractUpdate: () => {},
      onContractUpdateNotification: (n: UpdateNotification) => {
        const data = n.key?.instance?.data ?? [];
        this.notify(b58encode(new Uint8Array(data)));
      },
      onContractNotFound: (id) => {
        // handler type: (instanceId: ContractInstanceId) => void — it's a
        // Uint8Array alias (see stdlib .d.ts line 50: bytes(): ContractInstanceId)
        const data = new Uint8Array((id as unknown as Uint8Array) ?? []);
        this.onNotFound(b58encode(data));
      },
      onSubscribeResponse: () => {},
      onDelegateResponse: () => {},
      onErr: (err: HostError) => this.onErr(err.cause),
      onOpen: () => {
        this.connected = true;
        this.openResolve();
        this.onConnectionChange(true);
      },
      onClose: () => {
        this.connected = false;
        this.onConnectionChange(false);
      },
    };
    this.opened = new Promise((res) => (this.openResolve = res));
    this.wsApi = new FreenetWsApi(new URL(wsUrl), handler, "");
    this.watchRefusals();
  }

  /**
   * Read the node's REFUSAL frames off the socket (t_76104c7c).
   *
   * A contract that rejects a delta is answered — but the answer is stamped
   * `HostResponseType.Ok` while its payload is an Error table
   * (`freenet-stdlib` `ClientError::into_fbs_bytes`; see refusal-frame.ts for
   * the measurement and the source receipts), so the stdlib's own dispatcher
   * drops it and the request pends its full 30 s before rejecting with the
   * blanket "Request timeout". Tailing the raw frames lets this client read
   * the contract's own wording and settle a refused write immediately.
   *
   * This is a READER, not a second dispatcher: frames that are not refusals
   * are ignored and stay entirely the stdlib's business. If a future stdlib
   * removes the raw socket handle, the client degrades to today's behaviour
   * (30 s timeout) — loudly, never silently.
   */
  private watchRefusals(): void {
    const sock = (this.wsApi as unknown as { ws?: WebSocket } | null)?.ws;
    if (!sock || typeof sock.addEventListener !== "function") {
      console.warn(
        "[freechan:conn] no raw WebSocket handle to read — contract refusals " +
          "will keep arriving as a 30 s 'Request timeout' (stdlib frame typing)",
      );
      return;
    }
    sock.addEventListener("message", (ev: MessageEvent) => {
      const data = ev.data as unknown;
      if (!(data instanceof ArrayBuffer)) return;
      const refusal = decodeRefusalFrame(new Uint8Array(data));
      if (!refusal) return;
      const inflight = this.inflightUpdate;
      // Attribution is op-aware: only the node's UPDATE class may settle the
      // pending update (refusal-frame.ts `settlesUpdate`).
      if (inflight && settlesUpdate(refusal, inflight.instanceB58)) {
        console.error(
          `[freechan:conn] update ${inflight.instanceB58.slice(0, 8)} REFUSED by the contract:`,
          refusal.reason,
        );
        inflight.reject(new Error(refusal.reason));
        return;
      }
      // Not ours to attribute (a GET, a PUT, or a write already settled):
      // keep the text — it is the only account of what happened. Deliberately
      // NOT routed to onErr, which renders a "Connection error:" banner: a
      // contract refusal is not a connection fault, and mislabelling it as one
      // is the same class of wrong answer this card exists to remove.
      console.error("[freechan:conn] host error frame:", refusal.raw.slice(0, 400));
    });
  }

  /** The update whose answer is still outstanding, for refusal attribution.
   *  Writes are serialized by the chain, so at most ONE update is in flight;
   *  the refusal frame names the contract instance, which is what makes the
   *  attribution exact rather than a guess. */
  private inflightUpdate: { instanceB58: string; reject: (e: Error) => void } | null = null;

  /** Resolves once the socket is actually OPEN (the stdlib sends eagerly). */
  private opened: Promise<void> = Promise.resolve();
  private openResolve: () => void = () => {};

  async waitUntilOpen(): Promise<void> {
    if (!this.connected) await this.opened;
  }

  private ws(): FreenetWsApi {
    if (!this.wsApi) throw new Error("not connected");
    return this.wsApi;
  }

  /**
   * Open (once) the single probe socket. Empty handler — probe sockets
   * never subscribe, so no notification/not-found callback can fire on
   * them, and the connection dot stays bound to the MAIN socket only.
   * `onOpen` resolves the socket's own open-promise (the stdlib sends
   * eagerly — same boot-race lesson as the main socket).
   */
  private takeProbeSocket(): { api: FreenetWsApi; opened: Promise<void> } {
    if (!this.probeApi) {
      let openResolve: () => void = () => {};
      const api = new FreenetWsApi(new URL(this.wsUrl), {
        onContractPut: () => {},
        onContractGet: () => {},
        onContractUpdate: () => {},
        onContractUpdateNotification: () => {},
        onContractNotFound: () => {},
        onSubscribeResponse: () => {},
        onDelegateResponse: () => {},
        onErr: () => {},
        onOpen: () => openResolve(),
      } as ResponseHandler, "");
      const opened = new Promise<void>((res) => (openResolve = res));
      this.probeApi = api;
      this.probeOpened = opened;
    }
    return { api: this.probeApi, opened: this.probeOpened };
  }

  /**
   * Exists-check GET on THE probe socket (single socket, report 009
   * §6.2): same wire shape as getState's GET, no subscribe flag. Returns
   * the state bytes, or null on the stdlib's 30 s timeout — the caller's
   * short race turns that into the 4 s exists-check. When the instance
   * is UNHOSTED the request pends the full 30 s server-side (local mode
   * answers no NotFound); under 0.4.0 correlation that pend occupies its
   * own key lane, so other probes (different instances) still start and
   * answer immediately — the pool's isolation job, done by the library.
   * Failures are LOGGED here (the silent-pend regression lesson: quiet
   * queues hide the diagnosis).
   */
  async probeGetState(instanceB58: string): Promise<Uint8Array | null> {
    if (this.probeInFlight >= V2Conn.PROBE_INFLIGHT_MAX) {
      // Defensive bound only (correlation removed the old starvation):
      // a burst past 6 concurrent probes indicates a caller loop gone
      // wrong — fail THAT check loudly rather than pile up.
      console.warn(`[freechan:conn] probe in-flight cap (${V2Conn.PROBE_INFLIGHT_MAX}) hit for ${instanceB58.slice(0, 8)}`);
      throw new Error(`probe in-flight cap hit (${instanceB58.slice(0, 8)})`);
    }
    this.probeInFlight++;
    try {
      return await this.runProbe(this.takeProbeSocket(), instanceB58);
    } finally {
      this.probeInFlight--;
    }
  }

  private async runProbe(
    sock: { api: FreenetWsApi; opened: Promise<void> },
    instanceB58: string,
  ): Promise<Uint8Array | null> {
    const t0 = Date.now();
    try {
      await sock.opened;
      const resp: GetResponse = await sock.api.get(
        new GetRequest(this.keyOf(instanceB58), false, false, false),
      );
      const ms = Date.now() - t0;
      if (ms > 1000) console.debug(`[freechan:conn] probe ${instanceB58.slice(0, 8)} answered in ${ms} ms (hosted, slow answer)`);
      return new Uint8Array(resp.state);
    } catch (e) {
      const ms = Date.now() - t0;
      const kind = V2Conn.classifyTimeout(e);
      if (kind === "op-timeout") {
        // The expected unhosted shape: 30 s stdlib pend, caller's race
        // already returned. Debug level — it is the probe's NORMAL
        // answer for "not hosted"; error level only for real failures.
        console.debug(`[freechan:conn] probe ${instanceB58.slice(0, 8)} op-timeout after ${ms} ms (unhosted pend — retry/race owns the verdict)`);
      } else {
        console.error(`[freechan:conn] probe ${instanceB58.slice(0, 8)} failed after ${ms} ms:`, String(e).slice(0, 160));
      }
      throw e;
    }
  }



  private notify(instanceB58: string): void {
    this.onUpdateNotification(instanceB58);
  }

  private keyOf(instanceB58: string): ContractKey {
    return ContractKey.fromInstanceId(instanceB58);
  }

  /**
   * Instance → code hash map for UPDATEs: the node gates an UPDATE on the
   * key carrying the 32-byte code hash (freenet-core#4978) — an UPDATE
   * addressed by instance id alone is rejected. Pages register every
   * instance they know the wasm for (index/registry from the bootstrap,
   * thread/tag/user-shard at derivation time).
   */
  private codeHashes: Map<string, string> = new Map();

  registerCodeHash(instanceB58: string, codeHashB58: string): void {
    // Fail-fast at the registration site (t_17c04a34): storing a falsy
    // hash would silently degrade every later UPDATE on this instance to
    // the doomed instance-only key the node rejects. A falsy input is a
    // bundle/derivation bug — surface it here, skip the poisoned entry.
    if (!codeHashB58) {
      console.warn(
        `[freechan:conn] registerCodeHash ${instanceB58.slice(0, 8)}: falsy code hash — registration skipped ` +
          `(UPDATEs to this instance would be node-rejected, freenet-core#4978)`,
      );
      return;
    }
    this.codeHashes.set(instanceB58, codeHashB58);
  }

  private keyForUpdate(instanceB58: string): ContractKey {
    // No silent instance-only fallback (t_17c04a34): an unregistered
    // instance is a caller bug — buildUpdateKey refuses loudly (the old
    // fallback shipped the empty-code key and the node rejected every
    // QuoteAttestation leg with "…got 0 bytes").
    return buildUpdateKey(instanceB58, this.codeHashes.get(instanceB58));
  }

  /** GET raw state bytes. Direct (NO chain): under 0.4.0 correlation a
   *  concurrent read for a different instance resolves in its own lane;
   *  a same-instance pair settles together (benign — same answer). */
  async getState(instanceB58: string): Promise<Uint8Array> {
    const resp: GetResponse = await this.ws().get(
      new GetRequest(this.keyOf(instanceB58), false, false, false),
    );
    return new Uint8Array(resp.state);
  }

    /** GET contract state. (Live updates DROPPED 2026-10-08, user ruling:
   *  the subscription layer was the entire B7 bug surface — node
   *  subscriber-slot pressure, silent rejections, re-mint churn — for a
   *  feature no caller commissioned. Pages fetch on navigation; a
   *  fetch-on-interval can be added later, subscription-free. Method
   *  name kept for call-site stability.) Reads are direct per 009 §6.2. */
  async getAndSubscribe(instanceB58: string): Promise<Uint8Array> {
    const resp: GetResponse = await this.ws().get(
      new GetRequest(this.keyOf(instanceB58), false, false, false),
    );
    return new Uint8Array(resp.state);
  }

    /** One signed delta to one instance — the fan-out primitive. Stays on
   *  the WRITE chain (posting serial per ADR 0037 D3; same-key puts must
   *  never be in flight together — report 009 §5.2).
   *
   *  t_cc9b1205 (user ruling 2026-10-15, launch-scope mitigation): the op
   *  first PACES per CONTRACT — a send to instance X waits until
   *  sendPaceMs() has elapsed since this connection's last send to the
   *  SAME instance. The node's UPDATE rate limiter silently drops routed
   *  updates from a (sender, contract) pair faster than its class's
   *  minimum interval (request class: 100 ms — freenet-core ring/
   *  update_rate_limit.rs MIN_UPDATE_INTERVAL), and the drop is silent
   *  to the originator: the client's ack comes from its LOCAL node, the
   *  drop happens on the routed relay leg, and no retry exists (#5510 —
   *  the "originator observes the failure and retries" log text is a
   *  lie as shipped). Our own fan-out trips exactly this: register→
   *  notice ride the same index instance back-to-back inside one outbox
   *  flush, and ADR 0037 Q2's register→notice→body sequence lands under
   *  the 100 ms pair budget on the routed leg. 200 ms is calibrated:
   *  strictly above the 100 ms budget, zero limiter rejection at that
   *  cadence (paced-rerun A/B, t_d7308a25). Ordering is untouched — the
   *  chain already serializes; only the inter-send gap changes. Residual
   *  risk ACCEPTED by the ruling (do not build around it here): burst
   *  shapes from reconnect-resync or two users replying seconds apart
   *  can still hit the limiter until the upstream mechanism
   *  (fix-5510-coalesced-repair) ships in deployed nodes; this pacing
   *  shapes only freechan's own client writes, and the upstream merge
   *  turns it into costless redundancy. */
  async sendDelta(instanceB58: string, deltaBytes: Uint8Array): Promise<void> {
    return this.chainNext(async () => {
      const paceMs = sendPaceMs();
      if (paceMs > 0) {
        const last = this.lastSendAtByInstance.get(instanceB58);
        const wait = paceGapMs(last ?? -Infinity, Date.now(), paceMs);
        if (wait > 0) await new Promise((r) => setTimeout(r, wait));
        // stamped at WIRE time (the limiter's clock is inter-arrival)
        this.lastSendAtByInstance.set(instanceB58, Date.now());
      }
      const delta = new DeltaUpdate(Array.from(deltaBytes));
      const data = new UpdateData(UpdateDataType.DeltaUpdate, delta);
      const wire = this.ws().update(new UpdateRequest(this.keyForUpdate(instanceB58), data));
      // A REFUSAL is not a delivery stall (t_76104c7c). The stdlib cannot see
      // the node's refusal frame, so left alone this promise pends 30 s and
      // rejects as "Request timeout" — the same string a dead node produces.
      // watchRefusals() settles it instead, with the contract's own wording;
      // the stdlib's own late rejection is swallowed here so the frame-decided
      // outcome is the only one that reaches the caller.
      wire.catch(() => {});
      const refused = new Promise<never>((_res, reject) => {
        this.inflightUpdate = { instanceB58, reject };
      });
      try {
        await Promise.race([wire, refused]);
      } finally {
        if (this.inflightUpdate?.instanceB58 === instanceB58) this.inflightUpdate = null;
      }
    }, `update ${instanceB58.slice(0, 8)}`);
  }

  /**
   * Exists-check: does this node hold the instance? Short-raced GET on
   * THE probe socket — an unhosted instance pends the stdlib's full 30 s
   * server-side, and on the probe socket that pend occupies its own key
   * lane, never the main socket's reads/writes. Same 4 s race as before.
   */
  async getStateTimeout(instanceB58: string, waitMs: number): Promise<Uint8Array | null> {
    try {
      return await Promise.race([
        this.probeGetState(instanceB58),
        new Promise<null>((res) => setTimeout(() => res(null), waitMs)),
      ]);
    } catch {
      return null;
    }
  }

  /**
   * PUT a new contract instance (thread-shard instantiation on OP
   * creation — ADR 0037 D3): full container (wasm + params + derived
   * key). The wasm ships in the app bundle, like the media contract.
   * ON THE WRITE CHAIN: PUTs are the writes the same-key rule protects.
   *
   * IMPORTANT: never re-PUT an instance the node already holds — a PUT
   * for an existing instance wedges the node's op pipeline (fresh PUT
   * resolves in ~300 ms, the next PUT for the same instance never
   * responds, and everything queued behind it times out too). Callers
   * must use putIfMissing(), which probes with a short GET first.
   */
  async putThreadShard(
    wasm: Uint8Array,
    paramsBytes: Uint8Array,
    initialState: Uint8Array,
  ): Promise<string> {
    // Derive the instance id sync (cheap) so the op label names WHICH
    // shard this PUT instantiates — the ghost-log fix's readable form.
    const instance = blake3(new Uint8Array([...blake3(wasm), ...paramsBytes]));
    return this.chainNext(async () => {
      const wasmHash = blake3(wasm);
      const code = new ContractCodeT(Array.from(wasm), Array.from(wasmHash));
      const container = new ContractContainer(
        ContractType.WasmContractV1,
        new WasmContractV1(
          code,
          Array.from(paramsBytes),
          // full key: instance + code hash — a one-arg key includes no
          // code, and the node then hosts a contract it cannot execute
          new ContractKey(instance, wasmHash),
        ),
      );
      // schema requires the relatedContracts field present (requiredField 8)
      await this.ws().put(
        new PutRequest(container, Array.from(initialState), new RelatedContractsT(), false, false),
      );
      return b58encode(instance);
    }, `put ${b58encode(instance).slice(0, 8)}`);
  }

  /**
   * PUT only when the instance isn't already held: a 4 s GET returns
   * something (possibly empty born-state) → already hosted, skip the
   * PUT; GET times out → unpublished, safe to PUT. Shared instances
   * (thread-shards for existing threads, tag shards) must go through
   * this, or the second PUT wedges the node's op pipeline (see
   * putThreadShard's invariant note).
   *
   * The probe GET and the put share the ${instance8} label, so
   * 'get cccf0b08 op-timeout' followed by 'put cccf0b08 …' reads as
   * ONE hosting sequence in the console.
   */
  async putIfMissing(
    instanceB58: string,
    wasm: Uint8Array,
    paramsBytes: Uint8Array,
    initialState: Uint8Array,
  ): Promise<"put" | "exists"> {
    const held = await this.getStateTimeout(instanceB58, 4000);
    if (held !== null) return "exists";
    await this.putThreadShard(wasm, paramsBytes, initialState);
    return "put";
  }

  /** Classification per op (D2 dial-back, 0037 close-out): the stdlib
   *  rejects EVERY request with Error("Request timeout") after 30 s —
   *  honest about the client's view, wrong about the delivery (cold
   *  first-instantiate PUTs land server-side minutes AFTER this).
   *  Those are 'pending', not 'failed': they are re-driven by the outbox
   *  re-flush / hosting retry. Genuine failures (socket closed, node
   *  rejection) still surface as console.error. */
  private static classifyTimeout(e: unknown): "op-timeout" | "failed" {
    return e instanceof Error && e.message === "Request timeout"
      ? "op-timeout"
      : "failed";
  }

  /** WRITE-ONLY serialization: PUTs/UPDATEs (posting stays serial by
   *  design per ADR 0037 D3; the chain additionally guarantees two
   *  same-key writes never ride the wire concurrently — under 0.4.0
   *  correlation one answer settles every same-key request, so a
   *  concurrent same-key put pair could mis-report the second as
   *  successful (report 009 §5.2). Reads do NOT pass through here. */
  private chainNext<T>(op: () => Promise<T>, label: string): Promise<T> {
    // Same-key tripwire (report 009 §11 rider 1, runtime half): a second
    // WRITE addressed to an instance whose write is still in flight is
    // exactly the shape the 0.4.0 correlation cannot disambiguate. The
    // chain already orders them — this assert documents WHY and screams
    // if a future refactor bypasses the chain. (Permanent test is the
    // other half: scripts/probe_correlation.mts family.)
    this.writeInFlight++;
    const done = () => { this.writeInFlight--; };
    const runOp = () =>
      op().then(
        (v) => { done(); return v; },
        (e) => {
          done();
          const kind = V2Conn.classifyTimeout(e);
          // start/done chatter removed (0038 D2 dial-back): a quiet
          // console is the healthy signal; log only outcomes that need
          // a human. 'op-timeout' at debug level — the retry machinery
          // owns recovery; a hard failure is the diagnostic event.
          if (kind === "op-timeout") {
            console.debug(`[freechan:conn] ${label} op-timeout (retry owns recovery)`);
          } else {
            console.error(`[freechan:conn] ${label} failed:`, String(e).slice(0, 160));
          }
          throw e;
        },
      );
    const run = this.chain.then(runOp, runOp);
    this.chain = run;
    return run;
  }

  /** Writes started but not yet settled (chain-internal diagnostics). */
  private writeInFlight = 0;
  /** Epoch ms of the last sendDelta WIRE touch per instance (t_cc9b1205
   *  per-contract pacing — the limiter's budget is per (sender, contract),
   *  so the map keys on the instance, never a global clock). */
  private lastSendAtByInstance = new Map<string, number>();
}

const wasmCaches: Map<string, Uint8Array> = new Map();
function cacheOf(file: string): Uint8Array | null {
  return wasmCaches.get(file) ?? null;
}
function cacheSet(file: string, bytes: Uint8Array): void {
  wasmCaches.set(file, bytes);
}

/** Bundle wasm fetch: app context uses fetch(); node/tooling reads public/ off disk. */
export async function fetchBundleWasm(file: string): Promise<Uint8Array> {
  const cached = cacheOf(file);
  if (cached) return cached;
  let bytes: Uint8Array;
  try {
    const res = await fetch("./" + file);
    if (!res.ok) throw new Error(`wasm fetch failed: ${res.status}`);
    bytes = new Uint8Array(await res.arrayBuffer());
  } catch {
    const fs: unknown = await import(/* @vite-ignore */ ("node:fs" + "/promises"));
    bytes = new Uint8Array(
      await (fs as { readFile: (u: URL) => Promise<Uint8Array> }).readFile(
        new URL("../../public/" + file, import.meta.url),
      ),
    );
  }
  // A dev server answers a missing-wasm fetch with the SPA fallback
  // (index.html, HTTP 200 — res.ok above), and the node then rejects the
  // PUT'd HTML as contract code with a bare "compile: expected `(`" after
  // the client's full request timeout. Fail-CLOSED instead: anything not
  // starting with the \0asm magic is an error naming the file (test machine
  // seal 2026-10-02: missing media_contract.wasm PUT'd index.html as code).
  assertWasmMagic(bytes, file);
  cacheSet(file, bytes);
  return bytes;
}

/** Every wasm the client ever PUTs as contract code must be real wasm. */
export function assertWasmMagic(bytes: Uint8Array, label: string): void {
  const ok =
    bytes.length > 4 && bytes[0] === 0x00 && bytes[1] === 0x61 && bytes[2] === 0x73 && bytes[3] === 0x6d;
  if (!ok) {
    const head = Array.from(bytes.slice(0, 4))
      .map((b) => b.toString(16).padStart(2, "0"))
      .join(" ");
    throw new Error(
      `${label} is not a WebAssembly module (starts with ${head}) — ` +
        `the file is missing from web/public/ and the dev server likely served the SPA fallback; ` +
        `rebuild the contracts / run the setup script's wasm staging step`,
    );
  }
}

/** The OP's thread-shard wasm (bundle file thread_shard.wasm). */
export async function fetchThreadWasm(): Promise<Uint8Array> {
  return fetchBundleWasm("thread_shard.wasm");
}

/** The per-author user-shard wasm (bundle file user_shard.wasm). */
export function fetchUserShardWasm(): Promise<Uint8Array> {
  return fetchBundleWasm("user_shard.wasm");
}

/** The name-registry wasm (bundle file name_registry.wasm). */
export function fetchRegistryWasm(): Promise<Uint8Array> {
  return fetchBundleWasm("name_registry.wasm");
}

/** The index wasm — also the tag-shard wasm (tag-mode params). */
export function fetchIndexWasm(): Promise<Uint8Array> {
  return fetchBundleWasm("index.wasm");
}
