// WP4 router (ADR 0037 D2) — the `Route` union and id-display helpers,
// sofiechan URL parity. Named for the routing vocabulary it owns; the
// hash → route parser itself is `app/route.ts`.
//
// Routes (all hash fragments; one index.html fetch, the browser never
// navigates):
//   #/              homepage (index window)
//   #/new           compose (OP) — the + New thread button
//   #/p/<8-hex>     thread/post deep link (0021 D6 carried: the OP's
//                   hex opens the thread at top; a reply's hex opens
//                   the containing thread scrolled to that reply)
//   #/t/<tag>       tag page — tags ONLY ([a-z0-9-], 0025's charset)
//   #/u/<name>      profile (claimed names only — D3's login gate
//                   means every poster has one; the transient
//                   no-claim window renders plain text, not links)
//
// The drafted `#/t/<tid>` thread route is WITHDRAWN (collided with
// `#/t/<tag>`); threads have no URL of their own — they are addressed
// by post id, exactly as sofiechan does it.

export type Route =
  | { view: "home" }
  | { view: "new" }
  | { view: "thread"; postHex: string }
  | { view: "tag"; tag: string }
  | { view: "user"; name: string };

// The Route union lives here, and so do the id-display helpers. The LIVE
// parser is `app/route.ts`'s (it reads `window.location.hash` and carries
// the trailing-slash rule); the byte-identical copy that used to sit in
// this file was unreferenced and was deleted with its parser and its
// private regexes (t_23161827). Do not re-add a second parser here.

/** The 8-hex display form of a post id (first 8 bytes, admin.rs map). */
export function hexPostId(postId32: Uint8Array | string): string {
  const bytes =
    typeof postId32 === "string" ? hexToBytes(postId32) : postId32;
  let s = "";
  for (let i = 0; i < 8; i++) s += (bytes[i] ?? 0).toString(16).padStart(2, "0");
  return s;
}

/** The 8-hex display form of a thread id — the thread's #/p address. */
export function hexThreadAddress(threadId32: Uint8Array): string {
  let s = "";
  for (let i = 0; i < 8; i++)
    s += (threadId32[i] ?? 0).toString(16).padStart(2, "0");
  return s;
}

function hexToBytes(hex: string): Uint8Array {
  const padded = hex.padStart(16, "0");
  const out = new Uint8Array(8);
  for (let i = 0; i < 8; i++)
    out[i] = parseInt(padded.slice(i * 2, i * 2 + 2), 16);
  return out;
}
