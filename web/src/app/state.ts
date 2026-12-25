/**
 * The shared mutable app store — the seam for the `main.ts` split (card 1/6).
 *
 * `main.ts` grew to 3,182 lines by absorbing boot, routing, every event
 * handler, compose, votes, previews, identity and the render shell. The
 * split extracts domain modules into `app/*` one at a time; those modules
 * must never import `main.ts` (that would close the cycle the split exists
 * to avoid). Everything they share lives here instead:
 *
 *   session  — the Ed25519 session identity (ADR 0012/0013), memory only
 *   ui       — transient chrome state: the status line, the compose form's
 *              chosen tags, the claim-surface return intent
 *   data     — cached/derived data: the (dormant) v1 name registry, the
 *              contract admission material, the per-thread shard cache
 *   appHooks — the one cross-module callback that cannot be a value:
 *              `render`, assigned by `main.ts` at load
 *
 * Mutation is direct property assignment (`ui.statusMsg = "…"`), because the
 * code being moved already writes these bindings — property names keep the
 * original identifiers so a reviewer (and a grep) can map old → new exactly.
 * State that no extracted module needs yet (the v1 `registry` map, the feed
 * pager, the DOM handles) stays in `main.ts` until its own card moves it, and
 * lands here at that point. The reply/thread compose `drafts` landed here with
 * card 4/6 (`app/compose.ts`), because the shell's input listeners still write
 * them and the module re-applies them after every render. The attached-image
 * feedback/File maps landed here with card 2/6 (`app/media.ts`), because the
 * shell's submit gates read them too.
 *
 * Dependency direction: `app/*` → `v2/*`, never `app/*` → `main.ts`.
 */
import type { ThreadShardClient } from "../v2/states";
import type { Route } from "./route";

/** A credential as the contract stores it (public body + issuer sig). */
export interface SkeletonKeyCredential {
  body: string;
  signature_b64: string;
}

/** An issuer certificate (public): body + master signature. */
export interface IssuerCert {
  body: string;
  signature_b64: string;
}

/** Admission material read from the contract's Parameters (ADR 0013, amended). */
export interface AdmissionMaterial {
  masterKeyB64: string;        // master_issuer_pubkey
  genesisIssuerCert: IssuerCert | null; // genesis issuer cert (public)
  authorizedIssuers: IssuerCert[];      // from contract state (public)
}

// ─── Identity (Ed25519 via Web Crypto API) ─────────────────────────────
//
// ADR 0012/0013 session identity: the user pastes a skeletonkey credential
// once per session; the UI parses it, verifies its issuer signature against
// the certified issuer (and the issuer cert against the master pubkey),
// derives the Ed25519 keypair from the seed, and signs posts with it.
// Memory-only: nothing is ever written to localStorage / IndexedDB.

export interface SessionState {
  keyPair: CryptoKeyPair | null;
  pubkeyBytes: Uint8Array | null;
  sessionName: string | null;
  /** The 32-byte ed25519 seed of the logged-in skeletonkey identity (memory-only). */
  sessionSeed: Uint8Array | null;
  /** The public credential (body + issuer sig, ADR 0013 amended) attached to
   *  every post/vote delta. The seed is NOT here — it never leaves the browser. */
  sessionCredential: SkeletonKeyCredential | null;
}

export const session: SessionState = {
  keyPair: null,
  pubkeyBytes: null,
  sessionName: null,
  sessionSeed: null,
  sessionCredential: null,
};

/** Transient UI state: the status line and the compose form's RAM-only tags. */
export interface UiState {
  statusMsg: string;
  /** Tags the user has chosen on the current new-thread form (ADR 0025 D8),
   *  held in RAM only; reset on form submit/navigation. */
  chosenTags: string[];
  /** Why the user is heading to the claim surface (chip → home, reply hint
   *  → back to the thread), recorded at click time. */
  claimReturn: string | null;
}

export const ui: UiState = {
  statusMsg: "",
  chosenTags: [],
  claimReturn: null,
};

/** Data cached by the shell: registries, admission material, thread shards. */
export interface AppData {
  /** Cached admission material; gates login until the contract parameters land. */
  admission: AdmissionMaterial | null;
  threadData: Map<string, ThreadShardClient>;
  threadDataFocus: string;
}

export const data: AppData = {
  admission: null,
  threadData: new Map(),
  threadDataFocus: "",
};

// ─── Compose drafts (card 4/6 of the main.ts split) ────────────────────
//
// Persisted pre-submit compose text. A `render()` rebuilds the form DOM from
// scratch, which would wipe whatever the user typed (including a `>>XXXX`
// just inserted by clicking a post number). Both sides need it: the shell's
// input listeners write it, `app/compose.ts` re-applies it into the freshly
// rendered box after every render, and the submit handlers spend it on
// success. Cleared once the post/reply is actually posted.

export const drafts: {
  pendingReplyDraft: string;
  pendingThreadTitle: string;
  pendingThreadText: string;
} = {
  pendingReplyDraft: "",
  pendingThreadTitle: "",
  pendingThreadText: "",
};

/**
 * Cross-module hook table. `main.ts` owns the DOM renderer AND the compose
 * submit gates, so it assigns these at module load; extracted `app/*` modules
 * call them instead of importing `main.ts`. Before the assignment each hook is
 * a no-op (nothing in an extracted module runs before the shell boots).
 *
 *   render               — the DOM renderer (`app/render.ts`)
 *   gateThreadPost       — the thread form's submit gate (title + body + tags +
 *                          attached-image validity)
 *   gateReply            — the reply form's submit gate (body + attached-image
 *                          validity + the v2 claim gate)
 *   attachEventListeners — the per-route listener wiring, called at the tail of
 *                          `render()` (card 5/6: the renderer moved out, the
 *                          wiring stayed in `main.ts`)
 *   ensureRouteLoaded    — the page-data load kick the four v2 page bridges
 *                          call before they render (same split)
 *
 * `app/media.ts` needs the two gates because clearing or validating an
 * attached image falls back to the form's own gate — those gates read the
 * image state below, which is why it lives here and not in that module.
 * `app/render.ts` needs the last two: it renders the shell and dispatches the
 * page, but wiring listeners and loading route data are the boot half.
 */
export const appHooks: {
  render: () => void;
  gateThreadPost: () => void;
  gateReply: () => void;
  attachEventListeners: (route: Route) => void;
  ensureRouteLoaded: (route: Route) => void;
} = {
  render: () => {},
  gateThreadPost: () => {},
  gateReply: () => {},
  attachEventListeners: () => {},
  ensureRouteLoaded: () => {},
};

// ─── Attached-image state (card 2/6 of the main.ts split) ──────────────
//
// Persisted across `render()` rebuilds, so it is shared two ways: `app/media`
// writes it from the file-picker path, and the shell's submit gates read it.
// It is state, not module-private bookkeeping, which is why it lands here
// rather than travelling as a parameter.

/** Result of validating an attached file image (empty = no file selected). */
export type ImageValidation =
  | { ok: true; label: string }
  | { ok: false; message: string }
  | { ok: null; message: "" };

/** Persisted image-feedback map keyed by feedback element id, so a render()
 *  (which rebuilds the form DOM) can re-apply the last validation. */
export const pendingImageFeedback: Record<string, ImageValidation> = {};

/**
 * Held File objects per form (same keys), so a failed submit's render() can
 * restore the attachment into the rebuilt input. A FileList CANNOT survive a
 * DOM rebuild (browser security), while the persisted feedback can — the
 * mismatch once showed "✓ AVIF, size ok" over an input that had lost its
 * file, and the retry silently posted text-only (test machine seal, 2026-10-02).
 * Cleared ONLY on confirmed submit success or explicit user removal
 * (D3/ADR 0038: drafts are client-owned until delivery confirms).
 */
export const pendingImageFiles: Record<string, File | null> = {
  "thread-image-feedback": null,
  "reply-image-feedback": null,
};
