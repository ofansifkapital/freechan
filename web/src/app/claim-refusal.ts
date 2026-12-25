/**
 * Claim refusals vs transient claim failures.
 *
 * `fileClaimV2` retries a failed claim three times, because a cold registry
 * times out while its hosting PUT lands (30-90 s) and the retry converges.
 * Not every failure deserves a retry: the registry refuses permanently when
 * the name is already claimed by another key, when the key already holds a
 * claim, when the name breaks the charset rules, or when the signature does
 * not verify. Retrying those costs the user ~24 s of "registry still
 * starting" before a raw exception string arrives, which reads as a hang.
 *
 * This module keeps the classifier pure and DOM-free so the offline gate
 * (`web/scripts/verify_claim_refusal.mts`) can assert the whole table.
 *
 * Contract-side sources: contracts/freechan-name-registry/src/lib.rs -
 * name taken (l.147), key already claimed (l.141), invalid name (l.123),
 * claim signature invalid (l.133).
 */

/** The one sentence the UI uses for a name another key already holds. */
export const NAME_TAKEN_MESSAGE = "That name is already claimed — pick another.";

/** Message to show immediately, or null when the failure may be transient. */
export function claimRefusalMessage(err: unknown): string | null {
  const text = err instanceof Error ? err.message : String(err ?? "");
  if (/already claimed by another key/i.test(text)) {
    return NAME_TAKEN_MESSAGE;
  }
  if (/author key already claimed/i.test(text)) {
    return "This key already has a name — names are permanent once claimed.";
  }
  if (/invalid name/i.test(text)) {
    return "That name is not allowed: 1-24 characters, lowercase letters, digits and underscore only.";
  }
  if (/claim signature invalid/i.test(text)) {
    return "The claim could not be verified. Reload and try again.";
  }
  return null;
}

/** Does another key already hold `name` in the live registry mirror?
 *
 *  This exists because the NODE DOES NOT REPORT CONTRACT REFUSALS to the
 *  client: a delta the registry rejects comes back as the stdlib's blanket
 *  30 s "Request timeout", so `claimRefusalMessage` never sees the contract's
 *  wording (probe: web/scripts/probe_claim_refusal_live.mts — a free name is
 *  accepted at once, a taken one times out). The subscribed mirror is the
 *  only local truth, so the taken-name case is caught here, BEFORE the send,
 *  and re-checked after a failed send so the user gets a sentence instead of
 *  "Request timeout". The contract still enforces uniqueness; this is UX.
 */
export function nameTakenByOther(
  claims: Map<string, string>,
  vkHex: string,
  name: string,
): boolean {
  for (const [key, claimed] of claims) {
    if (claimed === name && key !== vkHex) return true;
  }
  return false;
}
