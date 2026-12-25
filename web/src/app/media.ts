/**
 * Media — the compose form's attach path and the media-contract upload/verify
 * path (ADR 0034, WP1). Split out of `main.ts` (card 2/6 of the main.ts split).
 *
 * Two halves that share one surface:
 *
 *   attach  — the file-picker/AVIF-sniffing pre-submit validation
 *             (ADR 0002 early-fail): `onImageFileSelected`, the persisted
 *             feedback + held-File maps (they live in `./state`, because the
 *             submit gates in `main.ts` read them), `restoreImageFile` /
 *             `reapplyImageFeedback` for the render() rebuild, and
 *             `clearSelectedImage`.
 *   publish — `uploadMediaContract` (one write-once media instance per image)
 *             and `verifyRenderedMedia` (the fail-closed post-render
 *             fetch + BLAKE3 check that swaps a verified object URL in).
 *
 * `web/src/media.ts` stays the packaging/format module (packMediaBundle,
 * mediaUrl, the MAX_* caps); this module is the UI-side flow that calls it.
 *
 * Same rules as every `app/*` module: import shared state from `./state` and
 * DOM/format helpers from `./dom`, never from `main.ts`. The submit-button
 * gates still live in the shell (later cards own them), so they are reached
 * through the `appHooks` callback table.
 */
import { blake3 } from "@noble/hashes/blake3.js";
import bs58 from "bs58";
import {
  packMediaBundle,
  mediaUrl,
  verifyMediaBytes,
  imageTooLargeMessage,
  type PackedMedia,
} from "../media";
import { assertWasmMagic } from "../v2/conn";
import { connV2 } from "../v2/runtime";
import { escapeHtml, setStatus } from "./dom";
import {
  appHooks,
  pendingImageFeedback,
  pendingImageFiles,
  type ImageValidation,
} from "./state";

// Media-contract code hash (base58) — written by `cargo make media-code-hash`
declare const __MEDIA_CONTRACT_CODE__: string;

// ─── Pre-submit image validation (ADR 0002 early-fail) ─────────────────
// The size cap is NOT a number of its own: MAX_IMAGE_BYTES/MAX_IMAGE_LABEL
// come from media.ts and are derived from the media contract's payload cap
// (MAX_PAYLOAD_SIZE, ADR 0034 D5 = 4 MB). The UI pre-validates so users get
// immediate feedback instead of a 30-second WebSocket timeout when the
// contract rejects the post; the contract stays the hard backstop.
// The file input's `accept="image/avif"` only filters the OS file-picker; it
// is NOT a guarantee (drag-and-drop / "All files" bypass it). So on selection
// we validate the actual file bytes up front — both the AVIF magic (ftyp box)
// and the size cap — and show inline ✓/✗ feedback + disable the Post button
// while an attached image is invalid. The contract remains the hard backstop.
//
// AVIF is ISO-BMFF: the `ftyp` box is size(4) + "ftyp"(4) + major_brand(4) +
// minor_version(4) + compatible_brands[]. So within the leading bytes:
//   bytes 4..8  = "ftyp" box type
//   bytes 8..12 = major brand   ("avif" still image, "avis" animated sequence)
//   bytes 12..16= minor version
//   bytes 16+   = compatible brands (some encoders write the AVIF brand only
//                 here, so we scan a few of them when the major brand isn't).
function isAvifImage(bytes: Uint8Array): boolean {
  if (bytes.length < 12) return false;
  const b = (s: number) => bytes[s];
  if (b(4) !== 0x66 || b(5) !== 0x74 || b(6) !== 0x79 || b(7) !== 0x70) return false;
  const isAvifBrand = (o: number) =>
    bytes.length >= o + 4 &&
    b(o) === 0x61 && b(o + 1) === 0x76 && // "av"
    b(o + 2) === 0x69 && b(o + 3) === 0x66; // "if"
  const isAvisBrand = (o: number) =>
    bytes.length >= o + 4 &&
    b(o) === 0x61 && b(o + 1) === 0x76 && // "av"
    b(o + 2) === 0x69 && b(o + 3) === 0x73; // "is"
  if (isAvifBrand(8) || isAvisBrand(8)) return true;
  // scan a few compatible brands (each is 4 bytes) after the major brand
  for (let o = 16; o + 4 <= bytes.length && o < 16 + 16; o += 4) {
    if (isAvifBrand(o) || isAvisBrand(o)) return true;
  }
  return false;
}

/** Validate an attached File against the AVIF-format + size-cap rules. */
function validateAttachedImage(file: File | null): ImageValidation {
  if (!file) return { ok: null, message: "" };
  const tooLarge = imageTooLargeMessage(file.size);
  if (tooLarge) return { ok: false, message: tooLarge };
  // Size is fine; the AVIF magic-byte check needs the first bytes. Read just
  // the header (16 bytes is enough for the ftyp box + brands).
  return { ok: true, label: "" }; // filled in by async read below
}

/**
 * Run the full pre-submit image check on a file input and show inline
 * feedback + gate the submit button. Re-applied after render() via
 * reapplyImageFeedback().
 */
export function onImageFileSelected(inputEl: HTMLInputElement, feedbackId: string, buttonId: string): void {
  const fb = document.getElementById(feedbackId);
  const removeBtn = document.getElementById(feedbackId.replace("-feedback", "-remove"));
  const file: File | null = inputEl.files && inputEl.files[0] ? inputEl.files[0] : null;
  const set = (img: ImageValidation) => {
    if (fb) {
      fb.textContent = img.ok === null ? "" : img.ok ? "✓ AVIF, size ok" : img.message;
      fb.className =
        "username-feedback " + (img.ok === null ? "" : img.ok ? "feedback-ok" : "feedback-err");
    }
    // persist so a later render() re-applies the same state
    if (img.ok === null) delete pendingImageFeedback[feedbackId];
    else pendingImageFeedback[feedbackId] = img;
    // show the "remove image" button only while a file is attached
    if (removeBtn) removeBtn.style.display = img.ok === null ? "none" : "inline-block";
    gateImageButton(inputEl, buttonId, img);
  };
  if (!file) {
    pendingImageFiles[feedbackId] = null;
    set({ ok: null, message: "" });
    return;
  }
  pendingImageFiles[feedbackId] = file;
  const sizeCheck = validateAttachedImage(file);
  if (!sizeCheck.ok) {
    set(sizeCheck);
    return;
  }
  // size ok -> check the AVIF magic bytes async
  inputEl.files![0]
    .slice(0, 32)
    .arrayBuffer()
    .then((buf) => {
      const bytes = new Uint8Array(buf);
      set(
        isAvifImage(bytes)
          ? { ok: true, label: "" }
          : { ok: false, message: "Not an AVIF image (.avif required)" },
      );
    });
}

/**
 * Clear a selected image file from a compose form: reset the file input, wipe
 * the persisted validation feedback, hide the "remove" button, and re-gate the
 * submit button. Mirrors tag-chip removal (a selected-but-unwanted image can be
 * dropped before posting).
 */
export function clearSelectedImage(inputEl: HTMLInputElement, feedbackId: string, buttonId: string): void {
  inputEl.value = ""; // clears input.files
  const removeBtn = document.getElementById(feedbackId.replace("-feedback", "-remove"));
  if (removeBtn) removeBtn.style.display = "none";
  const fb = document.getElementById(feedbackId);
  if (fb) {
    fb.textContent = "";
    fb.className = "username-feedback";
  }
  delete pendingImageFeedback[feedbackId];
  pendingImageFiles[feedbackId] = null;
  gateImageButton(inputEl, buttonId, { ok: null, message: "" });
}

/** Put a held File back into a freshly rendered file input (no-op when the
 *  input already carries a file — no rebuild happened). */
export function restoreImageFile(feedbackId: string): void {
  const file = pendingImageFiles[feedbackId];
  if (!file) return;
  const inputId = feedbackId === "thread-image-feedback" ? "thread-image" : "reply-image";
  const inputEl = document.getElementById(inputId) as HTMLInputElement | null;
  if (!inputEl || (inputEl.files && inputEl.files.length > 0)) return;
  try {
    const dt = new DataTransfer();
    dt.items.add(file);
    inputEl.files = dt.files;
  } catch (e) {
    console.warn("[freechan] could not restore image attachment after re-render:", e);
    return;
  }
  const buttonId = feedbackId === "thread-image-feedback" ? "post-btn" : "reply-btn";
  gateImageButton(inputEl, buttonId, pendingImageFeedback[feedbackId] ?? { ok: true, message: "" });
}

/** Re-apply a persisted image-validation message to a freshly rendered form. */
export function reapplyImageFeedback(): void {
  for (const id of Object.keys(pendingImageFeedback)) {
    const fb = document.getElementById(id);
    const img = pendingImageFeedback[id];
    if (!fb) continue;
    fb.textContent = img.ok === null ? "" : img.ok ? "✓ AVIF, size ok" : img.message;
    fb.className =
      "username-feedback " + (img.ok === null ? "" : img.ok ? "feedback-ok" : "feedback-err");
    // re-show the remove button for a re-rendered form with an image attached
    const removeBtn = document.getElementById(id.replace("-feedback", "-remove"));
    if (removeBtn) removeBtn.style.display = img.ok === null ? "none" : "inline-block";
    const inputId = id === "thread-image-feedback" ? "thread-image" : "reply-image";
    const buttonId = id === "thread-image-feedback" ? "post-btn" : "reply-btn";
    const inputEl = document.getElementById(inputId) as HTMLInputElement | null;
    if (inputEl) gateImageButton(inputEl, buttonId, img);
  }
}

/**
 * Gate the submit button while an attached image is invalid. When no image is
 * selected (or it validates clean), the button falls back to the normal rules:
 * the thread form's own title/body/tags gate, and (reply) no image restriction.
 */
function gateImageButton(inputEl: HTMLInputElement, buttonId: string, img: ImageValidation): void {
  const btn = document.getElementById(buttonId) as HTMLButtonElement | null;
  if (!btn) return;
  const hasFile = !!inputEl.files && inputEl.files.length > 0;
  if (!hasFile || img.ok === null) {
    if (buttonId === "post-btn") appHooks.gateThreadPost(); // thread keeps its own gate
    else appHooks.gateReply(); // reply: fall back to the full reply gate (B3 t_6866e5db — the bare `disabled = false` used to bypass the claim gate on image removal)
    return;
  }
  // an image is attached -> block while invalid
  btn.disabled = img.ok !== true;
}

// ─── Media upload (ADR 0034, WP1) ──────────────────────────────────────

/**
 * Publish an image as its own media contract (one write-once instance per
 * image) and return its addressing commitments:
 * - keyB58: the contract instance key (params = BLAKE3 of the xz payload);
 *   the gateway serves the image at /v1/contract/web/{keyB58}/image.avif.
 * - imageHashB58: BLAKE3 of the raw image bytes; the render path verifies
 *   fetched bytes against it before display.
 *
 * Both commitments are signed into the post (WP2's v2 Post carries them;
 * the 1.0 Post stays byte-frozen and keeps inline bytes — see ADR 0034
 * amendment). The media PUT happens BEFORE the post delta so the image is
 * hosted by the time any peer renders the post.
 */
let mediaWasmCache: Uint8Array | null = null;
export async function uploadMediaContract(image: Uint8Array): Promise<PackedMedia> {
  if (!__MEDIA_CONTRACT_CODE__ || __MEDIA_CONTRACT_CODE__ === "") {
    throw new Error("media contract code hash not configured (run cargo make media-code-hash)");
  }
  if (!mediaWasmCache) {
    const res = await fetch("./media_contract.wasm");
    if (!res.ok) throw new Error(`media contract wasm fetch failed: ${res.status}`);
    mediaWasmCache = new Uint8Array(await res.arrayBuffer());
    // Fail-closed vs the dev-server SPA fallback: a missing file here once
    // PUT'd index.html as contract code and every image post died at the
    // node with "compile: expected `(`" (test machine seal finding, 2026-10-02).
    assertWasmMagic(mediaWasmCache, "media_contract.wasm");
  }
  const packed = await packMediaBundle(image);
  // Instance id = BLAKE3(BLAKE3(wasm) || params) — mirrors stdlib
  // ContractInstanceId::from_params_and_code / generate_id exactly.
  const wasmHash = blake3(mediaWasmCache!);
  const instanceBytes = blake3(new Uint8Array([...wasmHash, ...packed.params]));
  const mediaKeyB58 = bs58.encode(instanceBytes);
  // The POST's media_key field must carry the INSTANCE id (the address the
  // node hosts and /v1/contract/web/{instance}/ serves), NOT the params —
  // the params are the contract's validation input (BLAKE3 of the payload),
  // a different byte string (ADR 0034 D5 note: media_key = the display
  // address = instance id; the payload hash stays inside the params only).
  // The render path derives the URL from this field, so a params-valued
  // media_key 404s every image (found by the image walk, 2026-10-02).
  // Idempotency probe + PUT via the V2 conn (ADR 0034): the v1 `api`
  // object (deleted with the v1 path, t_3b6d0e2a) was null on the v2-only
  // boot path, so the original api!.get/put calls threw "Cannot read
  // properties of null" on every image post — the image walk's first live
  // run caught it (2026-10-02). putIfMissing carries the same probe-first,
  // re-PUT-wedge-safe semantics on the v2 socket.
  setStatus("Uploading image...");
  try {
    await connV2().putIfMissing(mediaKeyB58, mediaWasmCache!, packed.params, packed.state);
    console.log("[freechan] media contract hosted:", mediaKeyB58);
    // instance-key'd view for the post's media_key field (see note above)
    return { ...packed, keyB58: mediaKeyB58 };
  } catch (e) {
    console.error("[freechan] media PUT failed:", e);
    throw new Error(`media upload failed: ${e}`);
  }
}

/**
 * Render a post's image for the gateway-hosted era (posts carrying
 * media_key — WP2 v2 posts). The <img> points at the gateway URL; a
 * post-render pass (verifyRenderedMedia) fetches the bytes, checks
 * BLAKE3 against the post's signed image_hash, and swaps the URL for an
 * object URL on match — or the media-unavailable placeholder on
 * mismatch/404. The initial src is left EMPTY so an unverified image is
 * never displayed even for a frame (fail-closed rendering).
 */
export function renderMediaKeyHtml(mediaKey: string, imageHash: string, cls: string): string {
  const clsAttr = escapeHtml(cls);
  // No src attribute at all (an empty src makes the browser re-request
  // the current page); verifyRenderedMedia sets it only after verification.
  return `<img class="${clsAttr}" alt="media loading…" data-media-key="${escapeHtml(mediaKey)}" data-media-hash="${escapeHtml(imageHash)}" />`;
}

/**
 * Post-render pass: for every img[data-media-key], fetch
 * /v1/contract/web/{key}/image.avif, verify BLAKE3(bytes) == image_hash,
 * and only then set src to the object URL. Verified: src = objectURL.
 * Unverified (mismatch) or unfetchable (404): placeholder, src stays
 * empty, alt explains. Fail-closed: bytes that don't match the
 * author-signed hash are never rendered.
 */
function hexToB58(hex: string): string | null {
  if (!/^[0-9a-f]+$/i.test(hex) || hex.length % 2 !== 0) return null;
  const bytes = new Uint8Array(hex.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return bs58.encode(bytes);
}
export async function verifyRenderedMedia(): Promise<void> {
  const imgs = document.querySelectorAll<HTMLImageElement>("img[data-media-key]");
  for (const img of imgs) {
    if (img.dataset.mediaVerified === "1") continue;
    // The renderers emit dataset keys/hashes as HEX (states.ts mediaKeyHex /
    // imageHashHex), but mediaUrl()/verifyMediaBytes() take B58 (the node's
    // HTTP path and the b58.decode inside). Convert here — one conversion
    // site instead of touching every renderer (shadowed-copy discipline).
    const key = hexToB58(img.dataset.mediaKey!);
    const hash = hexToB58(img.dataset.mediaHash!);
    if (!key || !hash) {
      img.alt = "media unavailable";
      continue;
    }
    try {
      const res = await fetch(mediaUrl(key));
      if (!res.ok) {
        img.alt = "media unavailable";
        continue;
      }
      const bytes = new Uint8Array(await res.arrayBuffer());
      const verified = await verifyMediaBytes(bytes, hash);
      if (!verified) {
        // Distinguish "bytes arrived but hash-mismatch" from the dev-server
        // SPA fallback (index.html, HTTP 200 — no /v1 proxy or missing
        // static route): the hash gate did its fail-closed job either way,
        // but the diagnosis differs (test machine seal 2026-10-02).
        const ctype = res.headers.get("content-type") || "";
        if (ctype.includes("text/html")) {
          console.warn(
            `[freechan] media ${key}: got HTML (${bytes.length}B) — the dev server answered the media URL with the SPA fallback; ` +
              `a /v1 proxy to the node's HTTP listener (or gateway serving) is missing`,
          );
          img.alt = "media misrouted (dev server fallback)";
        } else {
          img.alt = "media failed verification";
        }
        continue;
      }
      const mime = res.headers.get("content-type") || "image/avif";
      img.src = URL.createObjectURL(new Blob([verified.slice()], { type: mime }));
      img.alt = "image";
      img.dataset.mediaVerified = "1";
    } catch (e) {
      console.error("[freechan] media fetch failed:", key, e);
      img.alt = "media unavailable";
    }
  }
}
