// F1 (user, 2026-09-30): the sofiechan `> keywords` line on tag pages —
// the most frequent significant words across the text a page already
// holds. Pure client-side derivation from delivered state; no contract
// change, no wire change (client-derived keywords; ADR 0026 D4 carried
// to v2). Live-site parity (measured 2026-10-02, sofiechan.com
// /t/philosophy/, /t/politics/, /t/bookclub/, /t/meta/ — all 14 words):
//   <p class="preview mt0 mbh1">&gt; word word … word</p>
// directly under the page h1, plain text (no links, no frequency
// scaling), grey .preview colour despite the `>` prefix. The line is
// capped at MAX_KEYWORDS words — sofiechan renders exactly 14.
import { STOPWORDS } from "./stopwords.js";

/** sofiechan renders exactly 14 keywords on every tag page (measured on
 * four tags, 2026-10-02); user capped ours at the same number. */
export const MAX_KEYWORDS = 14;

/** sofiechan's tokenizer class: ASCII + Latin-1 + Latin Extended-A
 * (Turkish/German accented words tokenize whole), everything else is a
 * separator. Lowercase before matching; the class itself is
 * case-insensitive by construction of the input. */
const TOKEN_RE = /[^a-z0-9\u00C0-\u00FF\u0100-\u024F]+/;

/** Wordlet exclusions — candidate tokens that never belong in a
 *  keywords/word-cloud line, dropped before counting (ADR 0026 D4).
 *  ONE list so further wordlet classes are added here later, not
 *  inline in the scorer.
 *
 *  - `post-ref-hex8`: a `>>52cdd93a` post reference. TOKEN_RE splits
 *    off the `>>` (not in the token class), so the token that reaches
 *    this filter is the bare 8-hex post number — the literal
 *    `/^>>[a-f0-9]+$/` ADR form could never match (fix, 2026-10-13).
 *    freechan post numbers are always 8 hex.
 *  - `numeric`: digits only — years (2016, 1994), bare counts. */
export const WORDLET_EXCLUSIONS: ReadonlyArray<{ name: string; re: RegExp }> = [
  { name: "post-ref-hex8", re: /^[0-9a-f]{8}$/ },
  { name: "numeric", re: /^\d+$/ },
];

/** True when the token is an excluded wordlet (see WORDLET_EXCLUSIONS).
 *  The single shared candidate filter: thread, author, and tag word
 *  clouds all score through keywordsLine, so one call keeps them
 *  consistent. */
export function isExcludedWordlet(raw: string): boolean {
  return WORDLET_EXCLUSIONS.some(({ re }) => re.test(raw));
}

/** The texts a page's keywords line scores — the already-delivered text
 * the page renders (descriptor titles + notice previews). Never the
 * thread bodies: those live in thread-shards the list page never GETs. */
export function keywordsLine(texts: string[]): string | null {
  const freq = new Map<string, number>();
  for (const text of texts) {
    if (!text) continue;
    for (const raw of text.toLowerCase().split(TOKEN_RE)) {
      if (raw.length < 2) continue; // single characters carry nothing
      if (isExcludedWordlet(raw)) continue;
      if (STOPWORDS.has(raw)) continue;
      freq.set(raw, (freq.get(raw) ?? 0) + 1);
    }
  }
  if (freq.size === 0) return null;
  // Highest count wins; ties broken alphabetically so the line is
  // stable across re-renders (same state ⇒ same line, no flicker).
  const ranked = [...freq.entries()].sort(
    (a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1),
  );
  const words = ranked.slice(0, MAX_KEYWORDS).map(([w]) => w);
  return `&gt; ${words.map(escapeHtml).join(" ")}`;
}

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}
