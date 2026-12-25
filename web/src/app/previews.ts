/**
 * Hover link previews (ADR 0021 D3) — the `>>XXXX` popup for the v2 path,
 * split out of `main.ts` (card 2/6 of the main.ts split).
 *
 * Only the v2 flavour lives here. `showLinkPreviewV2` resolves the target
 * from the threadData shard cache (same-thread and cross-thread refs) and
 * renders it through the v2 renderer. The v1 flavour — a `posts` map that
 * nothing in the tree ever filled, so its popup always said "Post not
 * found" — was deleted with its content/thumbnail renderers and its
 * `.quotelink` hover registration (card t_61493272): no live page emits
 * `.quotelink` (v2 markup emits `.quoteref`).
 *
 * Dependency direction: `app/*` -> `v2/*` and `app/*` -> `./state`/`./dom`/
 * `./media`, never `app/*` -> `main.ts`.
 */
import * as v2render from "../v2/render";
import { hoverPlaceholderFor } from "../v2/tombstone";
import { indexState } from "../v2/runtime";
import { data } from "./state";
import { escapeHtml } from "./dom";
import { renderMediaKeyHtml, verifyRenderedMedia } from "./media";

// ─── Hover parent preview (ADR 0021 D3) ─────────────────────────────────

/** One reused `.link-preview` popup, appended to <body> on first hover. */
let linkPreviewEl: HTMLDivElement | null = null;

function ensureLinkPreview(): HTMLDivElement {
  if (!linkPreviewEl) {
    const el = document.createElement("div");
    el.className = "link-preview";
    document.body.appendChild(el);
    linkPreviewEl = el;
  }
  return linkPreviewEl;
}

export function hideLinkPreview(): void {
  if (linkPreviewEl) linkPreviewEl.style.display = "none";
}

/** v2 hover preview (0021 D3): the `.link-preview` popup and the ADR 0021
 *  positioning math (flip above on bottom overflow, right-align, overflow
 *  fade). The target lookup reads the threadData shard cache — hex8 →
 *  OP/replies of every thread the client holds (same-thread AND
 *  cross-thread targets resolve; a miss shows 'Post not found' per D5).
 *  Tombstone scrub (placeholder ruling 2026-10-27): a known-tombstoned
 *  target shows the armored placeholder block INSTEAD of content — see
 *  hoverPlaceholderFor in v2/tombstone.ts. */
export function showLinkPreviewV2(linkIdHex: string, anchor: HTMLElement): void {
  const el = ensureLinkPreview();
  // Tombstone scrub FIRST: a hover on a tombstoned source shows the
  // armored placeholder block, never the content or image — regardless
  // of which thread the hover lives in. Knowledge = any cached shard's
  // stored armor record ∪ the index's fan-out markers (boot-loaded, so
  // cross-thread hovers scrub too). Fail-closed: a marker that does not
  // verify renders nothing (the D5 popup), exactly like the in-thread
  // placeholder.
  const tPlaceholder = hoverPlaceholderFor(linkIdHex, data.threadData, indexState);
  let target: ContentPreviewTarget | null = null;
  if (tPlaceholder !== undefined) {
    // marker present but unverifiable → nothing of the post (fail-closed)
    el.innerHTML =
      tPlaceholder === null
        ? '<div class="rendered">Post not found</div>'
        : `<div class="nostyle">${tPlaceholder}</div>`;
  } else {
    target = renderContentPreview(el, linkIdHex);
  }

  el.style.display = "block";
  const rect = anchor.getBoundingClientRect();
  const top = rect.bottom + window.scrollY + 5;
  const left = rect.left + window.scrollX;
  el.style.top = `${top}px`;
  el.style.left = `${left}px`;

  // Flip above if it would overflow the viewport bottom (sofiechan math).
  const height = el.offsetHeight;
  if (top + height > window.innerHeight + window.scrollY) {
    el.style.top = `${rect.top + window.scrollY - height - 5}px`;
  }
  // Right-align if it would overflow the right edge.
  const width = el.offsetWidth;
  if (left + width > window.innerWidth) {
    el.style.left = `${Math.max(8, window.innerWidth - width - 8)}px`;
  }
  // Bottom fade toggle: scrollHeight > clientHeight (flagOverflow).
  el.classList.toggle("overflowing", el.scrollHeight > el.clientHeight);

  // The popup's media thumb renders outside the normal render() pass, so
  // the fetch+verify pass must be triggered here too (already-verified imgs
  // elsewhere on the page are skipped via data-media-verified). A
  // tombstoned placeholder carries no media — nothing to verify.
  if (target?.media) void verifyRenderedMedia();
}

/** One resolved hover target (the fields the popup + the media-verify
 *  trigger read). */
interface ContentPreviewTarget {
  authorHex: string;
  authorName: string | null;
  timestamp: number;
  content: string;
  media: { mediaKeyHex: string; imageHashHex: string } | null;
  threadHex8: string;
  postHex8: string;
}

/** The content popup for a NOT-tombstoned target (the 0021 D3 shape,
 *  unchanged). Returns the resolved target (null = D5 'Post not found'). */
function renderContentPreview(el: HTMLDivElement, linkIdHex: string): ContentPreviewTarget | null {
  let target: ContentPreviewTarget | null = null;
  for (const [tid, td] of data.threadData) {
    const cands: [string, { body: PostV2ClientBodyShim }][] = [];
    if (td.opHex && td.op) cands.push([td.opHex, td.op]);
    for (const [hex, p] of td.replies) cands.push([hex, p]);
    for (const [full, p] of cands) {
      if (full.startsWith(linkIdHex)) {
        target = {
          authorHex: p.body.authorHex,
          authorName: p.body.authorName,
          timestamp: p.body.timestamp,
          content: p.body.content,
          media: p.body.media,
          threadHex8: tid.slice(0, 8),
          postHex8: full.slice(0, 8),
        };
        break;
      }
    }
    if (target) break;
  }
  if (!target) {
    // Unresolvable reference (0021 D5): the D5 'Post not found' popup.
    el.innerHTML = '<div class="rendered">Post not found</div>';
    return null;
  }
  const name = target.authorName ?? `anon_${target.authorHex.slice(0, 8)}`;
  // sofiechan parity (F# hover-thumb): the preview includes the referenced
  // post's image as a compact thumbnail.
  // v2 posts carry media by key/hash (not raw bytes), so the thumb uses
  // renderMediaKeyHtml's fail-closed form — empty src until
  // verifyRenderedMedia fetches + BLAKE3-verifies the bytes; the CSS
  // (.link-preview .post-thumbnail) caps it to the popup thumb size.
  const thumb = target.media
    ? `<a class="preview-thumb-link" data-freenet-no-intercept href="#/p/${target.postHex8}">${renderMediaKeyHtml(target.media.mediaKeyHex, target.media.imageHashHex, "post-thumbnail preview-thumb")}</a>`
    : "";
  el.innerHTML = `
    <div class="nostyle">
      ${thumb}
      <h4 class="flexspace preview-header">
        <span class="anonid" style="background-color: ${v2render.chipColorPublic(target.authorHex)}">${escapeHtml(name)}</span>
        <span class="said-in">in thread <a data-freenet-no-intercept href="#/p/${target.threadHex8}">#${target.threadHex8}</a></span>
        <span class="preview-age" data-ts="${target.timestamp}">${v2RelativeTime(target.timestamp)}</span>
      </h4>
      <div class="rendered">${v2render.renderPreviewContent(target.content)}</div>
    </div>`;
  return target;
}

/** Local shim — the shape of PostV2Client.body main.ts needs here (the
 *  full states.ts type stays a v2-internal detail). */
interface PostV2ClientBodyShim {
  authorHex: string;
  authorName: string | null;
  timestamp: number;
  content: string;
  media: { mediaKeyHex: string; imageHashHex: string } | null;
}

/** relativeTime through the v2 renderer (the two renderers must agree on
 *  any timestamp's label — the shared-ladder rule). */
function v2RelativeTime(ts: number): string {
  return v2render.relativeTimePublic(ts);
}
