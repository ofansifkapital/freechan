/**
 * DOM / formatting helpers shared by `main.ts` and the extracted `app/*`
 * modules. Nothing here touches the network, the contracts, or app state
 * beyond the status line — it is the thin leaf that keeps extracted modules
 * from reaching back into `main.ts` for a two-line utility.
 *
 * Dependency direction: `app/*` → `v2/*`, never `app/*` → `main.ts`.
 */
import { appHooks, ui } from "./state";

/** Set the status line and re-render — the pair every status write needs. */
export function setStatus(msg: string): void {
  ui.statusMsg = msg;
  appHooks.render();
}

export function escapeHtml(s: string): string {
  const div = document.createElement("div");
  div.textContent = s;
  return div.innerHTML;
}

export function shortId(pubkey: Uint8Array): string {
  return Array.from(pubkey.slice(0, 8))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

/**
 * Deterministic pastel background for a pseudonym chip, so each author gets
 * a distinct colored "anonid" pill (mirroring sofiechan's per-nym colors).
 * Derived from the first 3 pubkey bytes. sofiechan stores a per-nym color
 * server-side; we derive ours from the key so all clients agree.
 */
export function chipColor(pubkey: Uint8Array): string {
  const [r, g, b] = Array.from(pubkey.slice(0, 3));
  // softly desaturate toward a light pastel so dark text stays readable.
  // 0.6*c + 160 spans 160..313; clamp at 255 so each channel stays 2 hex digits.
  const mix = (c: number) => Math.min(255, Math.round(c * 0.6 + 160));
  const hex = (n: number) => n.toString(16).padStart(2, "0");
  return `#${hex(mix(r))}${hex(mix(g))}${hex(mix(b))}`;
}

// ─── Timestamp Display (ADR 0003) ──────────────────────────────────────

/** Relative time string: "3d ago", "5h ago", "12m ago", "just now". */
export function relativeTime(ts: number): string {
  const now = Math.floor(Date.now() / 1000);
  const diff = now - ts;
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 2592000) return `${Math.floor(diff / 86400)}d ago`;
  if (diff < 31536000) return `${Math.floor(diff / 2592000)}mo ago`;
  return `${Math.floor(diff / 31536000)}y ago`;
}

/** Convert a Uint8Array or number[] to a base64 string (for data: URLs).
 *  Chunked, byte-preserving form (fixes the prior per-byte `+=` O(n²) loop and
 *  the Latin-1/InvalidCharacterError truncation for binary > 0x7F bytes). */
export function bytesToBase64(bytes: Uint8Array | number[]): string {
  const arr = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let binary = "";
  const CHUNK = 0x8000;
  for (let i = 0; i < arr.length; i += CHUNK) {
    binary += String.fromCharCode(...arr.subarray(i, i + CHUNK));
  }
  // btoa accepts the full 0..255 range; any byte is valid here.
  return btoa(binary);
}

/** Parse a full 64-hex-char (32-byte) id into bytes. Throws on any other
 *  length — the shard ids and post/target ids this decodes are all EXACT
 *  64-hex strings, so a short/long input is a caller bug, not a lookup miss.
 *  (Shared leaf: moved here with card 3/6 of the main.ts split.) */
export function bytesFromHex64(hex: string): Uint8Array {
  if (hex.length !== 64) throw new Error("expected 64 hex chars");
  const out = new Uint8Array(32);
  for (let i = 0; i < 32; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}
