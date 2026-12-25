// Anon prefill-name derivation (ADR 0038 D1): a seeded syllable
// combiner that turns a skeletonkey's public key into a pronounceable,
// deterministic, collision-light handle — replacing the raw
// anon_<hash8> prefill.
//
// Properties:
// - deterministic per key: same vk → same name on every client, every
//   session (the derivation is a pure function of public bytes)
// - no state: nothing tracks "which names are taken" here — the
//   registry's first-come-first-serve is the only scarcity mechanism,
//   consulted at claim time
// - 0025 charset by construction: generated from lowercase a-z only
// - infinite namespace: a phoneme-class seam rule plus a large
//   combinatorial space (~530k names with the fused profile below;
//   expansion is a data-table edit) keeps collisions rare
//
// Flavor: Turko-Mongol steppe × Lovecraftian cosmic — the two
// traditions share dark back vowels, guttural stops, and heavy liquid
// codas, so a single phonotactic profile serves both (ruthlessness
// with cosmic dread). The flavor is DATA; the engine never changes.

// ── the flavor is data: the fused profile ──────────────────────────────
const ONSETS = [
  "t", "ch", "k", "b", "d", "g", "kh", "zh", "th", "gh", "ny", "cth", "m", "n", "s", "z",
];
// dark, back-heavy nuclei (a o u weighted 2x by repetition, not luck)
const NUCLEI = ["a", "o", "u", "aa", "oo", "uu", "a", "o"];
const STEM_CODAS = ["n", "r", "m", "l", "g", "th", "gh", ""];
// fused suffix morphemes: Turkic titles + eldritch endings
const SUFFIXES = ["temur", "khan", "guul", "oth", "ath", "ul", "bek", "agh"];

// ── the engine ─────────────────────────────────────────────────────────

/** FNV-1a over the key bytes → 32-bit seed. */
function fnv1a(bytes: Uint8Array): number {
  let h = 0x811c9dc5;
  for (const b of bytes) {
    h ^= b;
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

/** xorshift32: returns a new PRNG function over the given 32-bit state. */
function xorshift(state: number): () => number {
  let s = state >>> 0;
  return () => {
    s ^= s << 13; s >>>= 0;
    s ^= s >>> 17;
    s ^= s << 5; s >>>= 0;
    return s / 0x100000000;
  };
}

/** Phoneme CLASS of a consonant cluster (guttural/nasal/liquid/stop/
 *  sibilant) — the seam rule works on classes, not letters: 'gh'+'kh'
 *  passes a letter check but reads doubled. */
function cls(cluster: string): string {
  if (/^(gh|kh|th|[gkht])/.test(cluster)) return "guttural";
  if (/^[nm]/.test(cluster)) return "nasal";
  if (/^[rl]/.test(cluster)) return "liquid";
  if (/^[tdb]/.test(cluster)) return "stop";
  return "sibilant";
}

const tailCls = (s: string): string => {
  const m = s.match(/(gh|kh|th|[^aeiou]+)$/);
  return m ? cls(m[0]) : "";
};
const headCls = (s: string): string => {
  const m = s.match(/^(gh|kh|th|[^aeiou]+)/);
  return m ? cls(m[0]) : "";
};

/**
 * The anon prefill name for a skeletonkey's verifying key.
 * Deterministic: same key → same name, no state, no coordination.
 */
export function anonName(vk: Uint8Array): string {
  const rng = xorshift(fnv1a(vk));
  const pick = <T,>(xs: T[]): T => xs[Math.floor(rng() * xs.length)];
  // stem: onset + nucleus + coda (+ a second pair half the time, for
  // agglutinated weight)
  let stem = pick(ONSETS) + pick(NUCLEI) + pick(STEM_CODAS);
  if (rng() < 0.5) stem += pick(NUCLEI) + pick(STEM_CODAS);
  // RULE 1 — cap vowel pile-ups: 3+ identical vowels collapse to two.
  stem = stem.replace(/([aeiou])\1\1+/g, "$1$1");
  // RULE 2 — no same-class consonant collision at the stem/suffix seam
  // ("khaaghkhan"): re-pick the suffix until the classes differ.
  let suffix = pick(SUFFIXES);
  for (let i = 0; i < 4 && tailCls(stem) === headCls(suffix); i++) {
    suffix = pick(SUFFIXES);
  }
  return "anon_" + stem + suffix;
}
