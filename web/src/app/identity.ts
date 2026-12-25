/**
 * Identity / authentication: the skeletonkey credential flow (ADR 0012/0013)
 * and the claim-name surfaces it feeds (ADR 0029 D2/D3, ADR 0038 D1).
 *
 * Extracted from `main.ts` (card 1/6 of the main.ts split) as a PURE MOVE:
 * same function bodies, same strings, same order of side effects. The only
 * edits are the module boundary itself — state reads/writes go through
 * `./state` (`session`, `ui`, `data`) and re-renders go through
 * `appHooks.render()` / `setStatus()` from `./dom`, because an extracted
 * module must never import `main.ts` (that is the cycle the split exists to
 * avoid). `main.ts` keeps the render shell, the router and the event wiring
 * and calls these functions.
 *
 * Dependency direction: `app/*` → `v2/*`, never `app/*` → `main.ts`.
 */
import { ed25519 } from "@noble/curves/ed25519.js";
import { anonNameFor } from "../v2/gate";
import { runtimeClaims, claimsMirrorLoaded, connV2, bootstrap, refreshClaims, boardBanWhy, boardBanListLoading } from "../v2/runtime";
import { appHooks, data, session, ui, type IssuerCert } from "./state";
import { setStatus, shortId } from "./dom";
import { claimRefusalMessage, nameTakenByOther, NAME_TAKEN_MESSAGE } from "./claim-refusal";

const B64_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/** Decode base64 → bytes without depending on atob's strictness.
 *  Whitespace is ignored, padding is optional; illegal chars make it return
 *  null instead of throwing, so callers can surface a clean error. */
function b64ToBytes(b64: string): Uint8Array | null {
  const clean = b64.replace(/\s+/g, "").replace(/=+$/, "");
  const out: number[] = [];
  let buf = 0, bits = 0;
  for (const ch of clean) {
    const v = B64_CHARS.indexOf(ch);
    if (v < 0) return null; // illegal character
    buf = (buf << 6) | v;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out.push((buf >> bits) & 0xff);
    }
  }
  return new Uint8Array(out);
}

export interface ParsedSkeletonKey {
  name: string;
  seedB64: string;      // unsigned user metadata (never forwarded)
  authorB64: string;    // signed public field
  amount: string;
  timestamp: string;
  sigB64: string;       // issuing-subkey signature over the public body
  /** Canonical public body (Version/Author/Amount/Timestamp — Name removed per ADR 0029 D1). */
  publicBody: string;
}

/**
 * Parse a clearsign skeletonkey (ADR 0013, amended). Fail-closed: unknown/missing
 * `Version` is rejected; the signed body is the PUBLIC fields only
 * (Version/Name/Author/Amount/Timestamp). The `Seed:` line is unsigned user
 * metadata — parsed for key derivation, never forwarded.
 */
export function parseSkeletonKey(text: string): ParsedSkeletonKey | null {
  // Everything between the two fences is the body (starts with a newline).
  const begin = text.indexOf("-----BEGIN SKELETONKEY-----");
  const sigFence = text.indexOf("-----BEGIN SKELETONKEY SIGNATURE-----");
  if (begin < 0 || sigFence < 0) return null;

  const body = text.slice(begin + "-----BEGIN SKELETONKEY-----".length, sigFence);
  const sigStart = text.indexOf("-----BEGIN SKELETONKEY SIGNATURE-----", sigFence);
  const sigEnd = text.indexOf("-----END SKELETONKEY SIGNATURE-----", sigFence);
  if (sigStart < 0 || sigEnd < 0) return null;
  const sigB64 = text.slice(sigStart + "-----BEGIN SKELETONKEY SIGNATURE-----".length, sigEnd).trim();

  const fields = new Map<string, string>();
  // The canonical (signed) public body: only the Version..Timestamp fields.
  let publicBody = "";
  for (const line of body.split("\n")) {
    if (!line.trim()) continue;
    const idx = line.indexOf(": ");
    if (idx > 0) {
      const key = line.slice(0, idx).trim();
      const val = line.slice(idx + 2).trim();
      fields.set(key, val);
      // Rebuild exactly the signed form: Version/Name/Author/Amount/Timestamp.
      if (["Version", "Author", "Amount", "Timestamp"].includes(key)) {
        publicBody += `${line}\n`;
      }
    }
  }
  if (fields.get("Version") !== "1") return null; // fail closed
  // Name removed per ADR 0029 D1 — display name is chosen at first post.
  // Login flow derives anon_<tag> from the pubkey after deriveKeypairFromSeed.
  const name = fields.get("Name") ?? "";
  const author = fields.get("Author");
  const seed = fields.get("Seed");
  const amount = fields.get("Amount");
  const timestamp = fields.get("Timestamp");
  // Author is required (signed); Seed is optional user metadata.
  if (!author || !amount || !timestamp) return null;

  return { name, seedB64: seed ?? "", authorB64: author, amount, timestamp, sigB64, publicBody };
}

/**
 * Verify the skeletonkey chain against the contract's data.admission material:
 *   1. the genesis issuer cert (and any authorized issuer certs) verify
 *      against master_issuer_pubkey (the master),
 *   2. the credential's issuing-subkey signature verifies against a certified
 *      issuer.
 * Uses @noble/curves (pure JS, byte-compatible with the contract's
 * ed25519-dalek verify_strict). No WebCrypto, no dev constant — the keys come
 * from the live contract parameters.
 */
export function verifySkeletonKey(p: ParsedSkeletonKey): boolean {
  if (!data.admission) return false;
  const masterKey = b64ToBytes(data.admission.masterKeyB64);
  const sig = b64ToBytes(p.sigB64);
  if (!masterKey || !sig || sig.length !== 64) return false;
  const bodyBytes = new TextEncoder().encode(p.publicBody);

  // Collect the certified issuers: genesis (Parameters) + authorized (state).
  const certs: IssuerCert[] = [];
  if (data.admission.genesisIssuerCert) certs.push(data.admission.genesisIssuerCert);
  certs.push(...data.admission.authorizedIssuers);

  for (const cert of certs) {
    const issuerB64 = certIssuer(cert);
    if (!issuerB64) continue;
    const issuerKey = b64ToBytes(issuerB64);
    if (!issuerKey || issuerKey.length !== 32) continue;

    // 1. Master verifies the issuer cert.
    const certBodyBytes = new TextEncoder().encode(cert.body);
    const certSig = b64ToBytes(cert.signature_b64);
    if (!certSig || certSig.length !== 64) continue;
    let certOk = false;
    try {
      certOk = ed25519.verify(certSig, certBodyBytes, masterKey);
    } catch { continue; }
    if (!certOk) continue;

    // 2. Issuer verifies the credential body.
    try {
      if (ed25519.verify(sig, bodyBytes, issuerKey)) return true;
    } catch { /* try next issuer */ }
  }
  return false;
}

/** Parse the `Issuer:` pubkey (base64) out of an issuer cert body. */
function certIssuer(cert: IssuerCert): string | null {
  for (const line of cert.body.split("\n")) {
    if (line.startsWith("Issuer: ")) return line.slice("Issuer: ".length).trim();
  }
  return null;
}

/**
 * Derive the Ed25519 author identity from a raw 32-byte seed using
 * @noble/curves (deterministic, matches ed25519-dalek/Rust signing bytes).
 * WebCrypto's raw-seed import is inconsistent across browsers (Firefox throws
 * 'invalid or illegal string'; only PKCS8 private keys are portable), so we
 * use noble for both public-key derivation and signing — one audited pure-JS
 * ed25519 that behaves identically everywhere and matches the contract.
 */
function deriveKeypairFromSeed(seedB64: string): { pubkey: Uint8Array; seed: Uint8Array } {
  const seed = b64ToBytes(seedB64);
  if (!seed || seed.length !== 32) {
    throw new Error("Seed must be 32 raw bytes (44 base64 chars)");
  }
  const pubkey = ed25519.getPublicKey(seed);
  return { pubkey, seed };
}

/** Paste → parse → verify → derive. Sets the session identity on success.
 *  Never throws — every failure surfaces as a status message. */
export async function loginWithSkeletonKey(text: string): Promise<boolean> {
  try {
    if (!data.admission) {
      setStatus("Authorized issuers not loaded yet — wait for the contract parameters, then try again.");
      return false;
    }
    const parsed = parseSkeletonKey(text);
    if (!parsed) {
      setStatus("Credential failed to parse (bad format / unknown version)");
      return false;
    }
    if (!verifySkeletonKey(parsed)) {
      setStatus("Credential rejected — signature does not verify against a certified issuer (master_issuer_pubkey chain)");
      return false;
    }
    const kp = deriveKeypairFromSeed(parsed.seedB64);
    session.keyPair = null; // noble handles signing; no WebCrypto keypair
    session.pubkeyBytes = kp.pubkey;
    session.sessionSeed = kp.seed;
    // ADR 0038 D1: the anon prefill is the seeded syllable generator
    // (anon_zorothul-style), not the raw hex tag. Same key -> same name.
    const anonPrefill = anonNameFor(session.pubkeyBytes);
    // Provisional name: the credential's own name, else the anon prefill.
    // ADR 0029 D3's "a returning member keeps their registered name" is
    // served a moment later by claimGateAfterLogin(), which reads the LIVE
    // registry mirror and overwrites this once the key's claim is known.
    // The v1 in-memory registry table that used to be consulted here was a
    // leftover nothing filled (t_aaf8e6f0): it always came back empty.
    session.sessionName = parsed.name || anonPrefill;
    // Remember the credential (public body + issuer sig) for post deltas.
    session.sessionCredential = { body: parsed.publicBody, signature_b64: parsed.sigB64 };
    ui.statusMsg = "";
    console.log("[freechan] Identity:", session.sessionName, shortId(session.pubkeyBytes));
    appHooks.render();
    // v2 claim gate (0037 D3): check the v2 registry for THIS key's claim.
    // Claimed → compose freely with the claim as the display name.
    // Unclaimed → the claim prompt (custom or the anon default); compose
    // gated until the claim is filed (reply button disabled, thread
    // submits route through the claim modal first).
    void claimGateAfterLogin(kp.pubkey);
    return true;
  } catch (err) {
    const e = err instanceof Error ? err : new Error(String(err));
    const domErr = err as DOMException;
    const detail = domErr?.name ? `${domErr.name} (code ${domErr?.code}): ${e.message}` : e.message;
    setStatus(`Login failed: ${detail}`);
    return false;
  }
}

/**
 * v2 claim gate (0037 D3): after login, check the registry mirror for this
 * key's claim. Claimed → displayName := claim (authoritative, the contract
 * enforces it anyway). Unclaimed → surface the prompt state; the claim
 * itself is filed by the FIRST compose action (auto-claim rides the same
 * outbox, claim-first ordering guaranteed by the sequential flush), so no
 * manual claim UI is needed mid-flow — but the composer shows the name
 * being claimed.
 */
async function claimGateAfterLogin(vk: Uint8Array): Promise<void> {
  const vkHex = Array.from(vk).map((b) => b.toString(16).padStart(2, "0")).join("");
  // wait for the registry mirror to land (connectV2 kicks it at open)
  let claims = runtimeClaims();
  for (let i = 0; i < 20 && claims.size === 0; i++) {
    await new Promise((r) => setTimeout(r, 250));
    claims = runtimeClaims();
  }
  const claimed = claims.get(vkHex) ?? null;
  if (claimed) {
    session.sessionName = claimed;
    console.log("[freechan:v2] registry claim:", claimed);
  } else {
    console.log("[freechan:v2] no registry claim — first post will auto-claim", session.sessionName);
  }
  appHooks.render();
}

/** File ClaimName into the registry (the outbox flush sends it).
 *  On a node that hasn't hosted the registry yet, connectV2's hosting PUT
 *  is still in flight (~25-30 s cold instantiate) and the first claim send
 *  times out client-side while the PUT lands server-side. Retry: a timed-out
 *  first attempt is followed by re-sends (the registry merge is idempotent
 *  for an identical claim — name+ts exact), so this converges. */
export async function fileClaimV2(name: string): Promise<boolean> {
  const sess = v2Session();
  if (!sess) return false;
  // The registry PUT from boot hosting is slow on a cold node (30-90 s);
  // sending a claim before it resolves just times out. Await hosting first
  // (bounded — don't hang the UI forever if the node never hosts).
  const { awaitBootHosting } = await import("../v2/runtime");
  await Promise.race([
    awaitBootHosting(),
    new Promise((r) => setTimeout(r, 120_000)),
  ]);
  const { buildClaim } = await import("../v2/compose");
  const { wrapClaim } = await import("../v2/wire");
  const claimVkHex = Array.from(sess.vk).map((x) => x.toString(16).padStart(2, "0")).join("");
  // Taken-name is decided LOCALLY: the node answers a registry refusal with
  // the stdlib's blanket 30 s "Request timeout" (probe_claim_refusal_live),
  // so the contract's wording never reaches this client. The subscribed
  // mirror already knows the name belongs to another key - say so now
  // instead of spending the retry ladder on it.
  if (nameTakenByOther(runtimeClaims(), claimVkHex, name)) {
    setStatus(NAME_TAKEN_MESSAGE);
    return false;
  }
  const claim = buildClaim(sess, name);
  const delta = wrapClaim(claim);
  for (let attempt = 1; attempt <= 3; attempt++) {
    try {
      await connV2().sendDelta(bootstrap().registry_instance_b58, delta);
      // Seed the local mirror: the registry now holds this claim (merge is
      // idempotent for an identical claim). Without this, a re-click's
      // hasClaimV2() reads the stale mirror, re-claims with a NEW ts —
      // which the registry rejects (immutable once claimed) — and the
      // session wedges.
      const vkHex = Array.from(sess.vk).map((x) => x.toString(16).padStart(2, "0")).join("");
      const { claims } = await import("../v2/runtime");
      claims.get(vkHex) ?? claims.set(vkHex, name);
      session.sessionName = name;
      setStatus(`Name claimed: ${name}`);
      return true;
    } catch (e) {
      // A refusal is permanent: show it at once instead of burning the
      // retry ladder (three sends, 24 s of sleeps) on a name the registry
      // will never accept (t_aaf8e6f0).
      const refusal = claimRefusalMessage(e);
      if (refusal) {
        console.error(`[freechan:v2] claim refused:`, e);
        setStatus(refusal);
        return false;
      }
      console.error(`[freechan:v2] claim attempt ${attempt}/3 failed:`, e);
      if (attempt < 3) {
        setStatus(`Claim: registry still starting — retrying (${attempt}/3)…`);
        await new Promise((r) => setTimeout(r, 12_000));
      } else {
        // A claim that timed out may have been REFUSED server-side (the node
        // reports both cases identically). Refresh the mirror once and, if the
        // name now belongs to someone else, say that instead of surfacing
        // "Request timeout".
        await refreshClaims();
        setStatus(
          nameTakenByOther(runtimeClaims(), claimVkHex, name)
            ? NAME_TAKEN_MESSAGE
            : `Claim failed: ${e}`,
        );
      }
    }
  }
  return false;
}

/** Record WHY the user is heading to the claim surface, so the success
 *  path can land them where their intent lives (chip → home, reply hint
 *  → back to the thread). Wired in attachEventListeners. */
export function recordClaimReturn(entry: string): void {
  ui.claimReturn = entry;
}

/** SessionIdentity from the v1 login state vars. */
export function v2Session(): import("../v2/compose").SessionIdentity | null {
  if (!session.sessionSeed || !session.pubkeyBytes || !session.sessionCredential) return null;
  return {
    seed: session.sessionSeed,
    vk: new Uint8Array(session.pubkeyBytes),
    displayName: session.sessionName ?? "",
    credential: session.sessionCredential,
  };
}

/** ADR 0029 name rules: [a-z0-9_], 1–24 chars, no leading/trailing
 *  underscore. (These are the registry's authoritative rules — the tag
 *  charset in 0025 is a different rule for a different field.) */
function validateClaimName(name: string): string | null {
  if (name.length < 1 || name.length > 24) return "Name must be 1..24 characters.";
  if (!/^[a-z0-9_]+$/.test(name)) return "Only lowercase letters, digits, and underscores (0029).";
  if (name.startsWith("_") || name.endsWith("_")) return "No leading/trailing underscore (0029).";
  const vkHex = session.pubkeyBytes ? Array.from(session.pubkeyBytes).map((b) => b.toString(16).padStart(2, "0")).join("") : "";
  // the registry maps vkHex -> name; a name is taken if any OTHER key holds it
  if (nameTakenByOther(runtimeClaims(), vkHex, name)) return NAME_TAKEN_MESSAGE;
  return null;
}

export async function onClaimNameClick(): Promise<void> {
  const input = document.getElementById("claim-name-input") as HTMLInputElement | null;
  const btn = document.getElementById("claim-name-btn") as HTMLButtonElement | null;
  if (!input || !btn) return;
  // t_7ea70a42: a board-banned session claims nothing — a claim is a delta
  // too, and the index refuses banned registrations anyway. The claim form
  // should never render for a banned session (renderNewThread's gate sits
  // in front of it); this is the same defense-in-depth layer the vote
  // handlers carry. The pre-index window refuses honestly.
  const claimBanWhy = boardBanWhy();
  if (claimBanWhy) {
    setStatus(claimBanWhy);
    return;
  }
  if (boardBanListLoading()) {
    setStatus("Waiting for the board ban list — try again");
    return;
  }
  const name = input.value.trim();
  const err = validateClaimName(name);
  if (err) {
    setStatus(err);
    return;
  }
  btn.disabled = true;
  const ok = await fileClaimV2(name);
  if (ok) {
    // Yield per the ENTRY POINT (user's test machine test, 2026-10-02): the
    // entry that led to the claim decides where the user lands after it.
    //   chip (standalone claim, no thread intent)  → homepage #/
    //   reply hint (came from a thread)            → back to the thread
    //   + new thread (compose intent)              → continue to compose
    // The entry is recorded at click time (recordClaimReturn) because the
    // hash alone can't distinguish "arrived via chip/hint" from "arrived
    // via + new thread" — both sit on #/new while claiming.
    const entry = ui.claimReturn;
    ui.claimReturn = null;
    if (entry === "chip") {
      window.location.hash = "#/";
    } else if (entry === "reply-hint") {
      window.history.back();
    } else {
      // #/new direct or + new thread: compose takes over (renderNewThread
      // now sees the seeded mirror). Re-enter the hash so the re-render
      // picks it up even if it was already #/new.
      window.location.hash = "#/";
      window.location.hash = "#/new";
    }
    return;
  }
  if (btn.isConnected) btn.disabled = false;
}

/** Read the username input, lowercase it, validate charset/length and global
 *  uniqueness (ADR 0029 D2/D3), update session.sessionName, and error if invalid.
 *  Returns true if valid. NO render() call — the caller handles that so form
 *  content (title, body, image) is not wiped on a validation failure. */
export function validateUsername(): boolean {
  const input = document.getElementById("post-username") as HTMLInputElement | null;
  if (!input || input.readOnly) return true; // registered user, no change
  const raw = input.value.trim().toLowerCase();
  if (!raw || raw.length > 24) {
    ui.statusMsg = "Display name must be 1–24 characters";
    return false;
  }
  if (!/^[a-z0-9_]+$/.test(raw)) {
    ui.statusMsg = "Display name: lowercase letters, digits, underscore only [a-z0-9_]";
    return false;
  }
  if (raw.startsWith("_") || raw.endsWith("_")) {
    ui.statusMsg = "Display name must not start or end with underscore";
    return false;
  }
  // Global-uniqueness is enforced by the contract on the claim itself
  // (name_registry lib.rs:147 -> "already claimed by another key"); the
  // client-side pre-check that used to sit here read a table nothing filled
  // and could never fire, so it was deleted with that table (t_aaf8e6f0).
  // The refusal now surfaces at claim time via claimRefusalMessage().
  session.sessionName = raw;
  input.value = raw; // show lowered version
  return true;
}

/** "set name" button click handler: validates and updates session.sessionName without
 *  triggering a full render() that would wipe the compose form. Shows inline
 *  feedback (green ✓ / red ✗ + message) next to the username row. */
export function onSetUsernameClick(): void {
  const fb = document.getElementById("post-username-feedback");
  if (validateUsername()) {
    ui.statusMsg = "";
    if (fb) {
      fb.textContent = "✓ name set";
      fb.className = "username-feedback feedback-ok";
    }
  } else {
    if (fb) {
      fb.textContent = ui.statusMsg;
      fb.className = "username-feedback feedback-err";
    }
  }
}

/** Clear the username feedback span when the user edits the input, so a stale
 *  "✓ name set" doesn't linger after the user changes the field. */
export function onUsernameInput(): void {
  const fb = document.getElementById("post-username-feedback");
  if (fb) {
    fb.textContent = "";
    fb.className = "username-feedback";
  }
}

// --- Claim gate predicates (moved here with card 3/6 of the main.ts split) ---
//
// Both are identity/claim reads, not vote state: the vote handlers consult
// them as defense in depth (t_702c638c — an unclaimed key's delta is rejected
// by the contract) and the shell's reply gate reads the same two. They live
// here so `app/votes.ts` can share them without importing `main.ts`.

/**
 * B3 (t_6866e5db, fix candidate c): distinguish "the registry mirror has
 * NOT loaded yet" from "this key is genuinely unclaimed". Both states
 * read as hasClaimV2() === false at the gate; only the first is the
 * transient "waiting" shape the acceptance test calls out. The mirror is
 * loaded iff refreshClaims() has completed its GET — the connectV2 boot
 * sequence drives it, and the runtime now RE-drives it on every registry
 * update notification (t_6866e5db's re-eval wiring), so claimsLoaded()
 * flips true within one roundtrip of the node's first registry state.
 */
export function waitingForRegistry(): boolean {
  if (!session.pubkeyBytes) return false; // not logged in — not the waiting state
  return !claimsMirrorLoaded();
}

/** Does the logged-in key hold a registry claim? (v2 registry mirror) */
export function hasClaimV2(): boolean {
  if (!session.pubkeyBytes) return false;
  const vkHex = Array.from(session.pubkeyBytes).map((b) => b.toString(16).padStart(2, "0")).join("");
  return runtimeClaims().has(vkHex);
}
