// Anon-name prefill helper (ADR 0038 D1).
//
// This module also carried the WP4 claim-gate helper quartet from the ADR
// 0037 D3 draft. None of the four had an importer: the live claim flow runs
// through runtime.ts's claim mirror and compose.ts's buildClaim/outbox path.
// They were deleted as dead exports (t_7a2e95da); anonNameFor is the
// module's surviving export surface.

import { bytes32FromHex } from "./wire";
import { anonName } from "./anonname";

/** The anon prefill (ADR 0038 D1): seeded syllable combiner —
 *  deterministic per key, pronounceable, collision-light. */
export function anonNameFor(vk: Uint8Array): string {
  return anonName(vk);
}

export { bytes32FromHex };
