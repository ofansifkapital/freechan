/**
 * Tombstone placeholder rendering (the 2026-10-27 placeholder ruling,
 * card t_5efeab2d) — ONE shape for every tombstoned post, OP or reply:
 * the admin's signed replacement of the post's display. The post STAYS
 * in place and COUNTS; body + image + votes are replaced by the armored
 * placeholder; the referenced-by hover shows the armored block, never
 * content.
 *
 * Everything here renders FROM a signed record and FAILS CLOSED: a
 * record whose signature does not verify against the board params'
 * admin_vk renders NOTHING — no content, no armor (an unverifiable
 * marker must neither censor silently nor leak the post).
 *
 * Format continuity: the v1 armored block (commit d1830c1, "tombstone
 * contents = armored admin block (closes troll-mimicry)") —
 *   -----BEGIN TOMBSTONE----- / body / -----BEGIN TOMBSTONE SIGNATURE-----
 *   / sig / -----END TOMBSTONE SIGNATURE-----
 * The body line is TombstoneRecordV2::armor_text()'s shape (post_hex of
 * the 8-hex short form): `~~ post xxxxxxxx removed by moderator: R ~~`.
 *
 * Signing layouts mirror common/src/v2/admin.rs byte-for-byte:
 *   TombstoneRecordV2: domain ‖ post_id(32) ‖ timestamp i64 LE ‖ reason
 *   TombstoneNotice:   domain ‖ post_id(32) ‖ thread_id(32) ‖ reason
 * (verify_tombstone_render.mts reconstructs both INDEPENDENTLY and
 * guards the layout — the verify_vote_signing lesson.)
 */
import { ed25519 } from "@noble/curves/ed25519.js";
import bs58 from "bs58";
import { boardBootstrap } from "./conn";
import type {
  RawTombstoneNoticeClient,
  RawTombstoneRecordClient,
} from "./states";

export const TOMBSTONE_RECORD_DOMAIN = "freechan:tombstone:v2:";
export const TOMBSTONE_NOTICE_DOMAIN = "freechan:tombstone-notice:v1:";

const enc = new TextEncoder();

/** The board params' admin vk (the tombstone records are admin-signed;
 *  verification keys off the same bootstrap the contracts bind). */
export function adminVkBytes(): Uint8Array {
  return bs58.decode(boardBootstrap().admin_vk_b58);
}

/** TombstoneRecordV2 signing bytes (admin.rs) — exported for the
 *  independent-layout guard; the verify path builds these itself. */
export function tombstoneRecordSigningBytes(rec: RawTombstoneRecordClient): Uint8Array {
  const domain = enc.encode(TOMBSTONE_RECORD_DOMAIN);
  const postId = bytesOf(rec.post_id);
  const b = new Uint8Array(domain.length + 32 + 8 + enc.encode(rec.reason).length);
  let o = 0;
  b.set(domain, o); o += domain.length;
  b.set(postId, o); o += 32;
  const view = new DataView(b.buffer);
  view.setBigInt64(o, BigInt(rec.timestamp), true); o += 8;
  b.set(enc.encode(rec.reason), o);
  return b;
}

/** TombstoneNotice signing bytes (admin.rs). */
export function tombstoneNoticeSigningBytes(notice: RawTombstoneNoticeClient): Uint8Array {
  const domain = enc.encode(TOMBSTONE_NOTICE_DOMAIN);
  const postId = bytesOf(notice.post_id);
  const threadId = bytesOf(notice.thread_id);
  const b = new Uint8Array(domain.length + 32 + 32 + enc.encode(notice.reason).length);
  let o = 0;
  b.set(domain, o); o += domain.length;
  b.set(postId, o); o += 32;
  b.set(threadId, o); o += 32;
  b.set(enc.encode(notice.reason), o);
  return b;
}

// Verification notes: NO memo. ed25519.verify is ~1ms and only
// tombstoned posts verify (a handful per render); a memo keyed on
// (sig, key) would answer a TAMPERED message with the original's
// verdict — the one cache that must never lie in a moderation path.

/** Verify a stored armor record against the admin vk (fail-closed:
 *  false on ANY verification problem). */
export function verifyTombstoneRecord(
  rec: RawTombstoneRecordClient,
  adminVk: Uint8Array = adminVkBytes(),
): boolean {
  let ok = false;
  try {
    // noble verify order: (signature, message, publicKey)
    ok = rec.signature != null && ed25519.verify(
      bytesOf(rec.signature),
      tombstoneRecordSigningBytes(rec),
      adminVk,
    );
  } catch {
    ok = false;
  }
  return ok;
}

/** Verify a fan-out marker copy against the admin vk (fail-closed). */
export function verifyTombstoneNotice(
  notice: RawTombstoneNoticeClient,
  adminVk: Uint8Array = adminVkBytes(),
): boolean {
  let ok = false;
  try {
    ok = notice.signature != null && ed25519.verify(
      bytesOf(notice.signature),
      tombstoneNoticeSigningBytes(notice),
      adminVk,
    );
  } catch {
    ok = false;
  }
  return ok;
}

// ─── armor text + html ───────────────────────────────────────────────────

const esc = (s: string): string =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

const bytesOf = (a: ArrayLike<number>): Uint8Array => Uint8Array.from(Array.from(a, (x) => x ?? 0));

const bytesHex = (a: ArrayLike<number>): string =>
  Array.from(a ?? [], (x) => (x ?? 0).toString(16).padStart(2, "0")).join("");

const b64 = (a: ArrayLike<number>): string => {
  let s = "";
  const arr = Array.from(a ?? [], (x) => x ?? 0);
  for (let i = 0; i < arr.length; i += 0x8000) {
    s += String.fromCharCode(...arr.slice(i, i + 0x8000));
  }
  return btoa(s);
};

/** The armor body line (TombstoneRecordV2::armor_text's shape). */
export function tombstoneArmorLine(postHex8: string, reason: string): string {
  return `~~ post ${postHex8} removed by moderator: ${reason} ~~`;
}

/** The v1-format armored block html (commit d1830c1 continuity): fences
 *  + body line + signature fence. Rendered inside .tombstone-armor. */
export function armorBlockHtml(bodyLine: string, sigB64: string): string {
  return (
    `<pre class="tombstone-armor">-----BEGIN TOMBSTONE-----\n${esc(bodyLine)}\n` +
    `-----BEGIN TOMBSTONE SIGNATURE-----\n${esc(sigB64)}\n` +
    `-----END TOMBSTONE SIGNATURE-----</pre>`
  );
}

/** The thread-view placeholder html from a stored armor record.
 *  VERIFIED record → the armored block; unverifiable → null (renders
 *  nothing — fail-closed in both directions). */
export function renderTombstoneRecordArmor(
  rec: RawTombstoneRecordClient,
  adminVk: Uint8Array = adminVkBytes(),
): string | null {
  if (!verifyTombstoneRecord(rec, adminVk)) return null;
  const hex8 = bytesHex(rec.post_id).slice(0, 8);
  return armorBlockHtml(tombstoneArmorLine(hex8, rec.reason), b64(rec.signature));
}

/** The list-row / hover placeholder from a fan-out marker copy.
 *  Same fail-closed rule. */
export function renderTombstoneNoticeArmor(
  notice: RawTombstoneNoticeClient,
  adminVk: Uint8Array = adminVkBytes(),
): string | null {
  if (!verifyTombstoneNotice(notice, adminVk)) return null;
  const hex8 = bytesHex(notice.post_id).slice(0, 8);
  return armorBlockHtml(tombstoneArmorLine(hex8, notice.reason), b64(notice.signature));
}

/** One-line placeholder text for compact list rows (the armor body
 *  line only — no fences, no signature wall in a 20-px row). Verified
 *  marker → the line; marker present but unverifiable → "" (the row
 *  renders nothing, fail-closed); no marker → caller never asks. */
export function noticePlaceholderText(
  postHex: string,
  notice: RawTombstoneNoticeClient | undefined,
  adminVk: Uint8Array = adminVkBytes(),
): string {
  if (!notice || !verifyTombstoneNotice(notice, adminVk)) return "";
  return tombstoneArmorLine(postHex.slice(0, 8), notice.reason);
}

// ─── hover resolution (0021 D3 popup + the 2026-10-27 leak fix) ─────────

/** The hover placeholder for one `>>hex8` link (pure; offline-gate
 *  driven). Sources, in order: any cached thread shard's stored armor
 *  record, then the index's fan-out marker copies (loaded at boot —
 *  the cross-thread knowledge per the ruling's REFERENCES section).
 *  Returns:
 *    string    — verified armored block html (show INSTEAD of content)
 *    null      — marker present but nothing verifiable → show nothing
 *                (the D5 'Post not found' popup; never the content)
 *    undefined — not known tombstoned → preview as today. */
export function hoverPlaceholderFor(
  linkIdHex: string,
  shards: Iterable<[string, { tombstoned: Set<string>; tombstoneRecords: Map<string, RawTombstoneRecordClient> }]>,
  idx: { tombstoned: Set<string>; tombstones: Map<string, RawTombstoneNoticeClient> } | null,
  adminVk: Uint8Array = adminVkBytes(),
): string | null | undefined {
  for (const [, td] of shards) {
    for (const [hex, rec] of td.tombstoneRecords) {
      if (hex.startsWith(linkIdHex)) {
        return renderTombstoneRecordArmor(rec, adminVk);
      }
    }
  }
  if (idx) {
    for (const [hex, notice] of idx.tombstones) {
      if (hex.startsWith(linkIdHex)) {
        return renderTombstoneNoticeArmor(notice, adminVk);
      }
    }
  }
  return undefined;
}
