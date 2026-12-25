/**
 * Reading the node's refusal frames (t_76104c7c).
 *
 * When a contract REFUSES a delta — `apply_delta` returns `Err` — the node
 * does answer: it sends an error frame carrying the contract's own wording.
 * That frame is STAMPED WRONG. `freenet-stdlib`'s `ClientError::into_fbs_bytes`
 * writes `response_type: HostResponseType::Ok` while the union payload is an
 * `Error` table (freenet-stdlib src/client_api/client_events.rs, `into_fbs_bytes`;
 * present in 0.8.5, 0.10.0 and the node's 0.12.1 pin). The TS client's
 * dispatcher switches on that discriminant, hits `case HostResponseType.Ok:
 * break;`, and silently DROPS the only evidence it was refused — the pending
 * request then pends the stdlib's full 30 s and rejects with the blanket
 * "Request timeout", the same string a dead node produces.
 *
 * Measured (web/scripts/probe_refusal_frame.mts, live smoke loop): a refused
 * delta produces a frame +31 ms after the send, union=Ok(4), payload decoding
 * as an Error table whose msg is
 *
 *   client error: update error for contract 5pdx…, reason: execution error:
 *   name-registry: author key already claimed `anon_livecheck` (immutable once claimed)
 *
 * and the client's promise still rejects at 30 014 ms with "Request timeout".
 *
 * This module is the decoder that reads that frame anyway: the union OFFSET is
 * present even when the discriminant lies, so the payload can be read as an
 * Error table regardless. It is pure and DOM-free so the offline gate
 * (`web/scripts/verify_refusal_frame.mts`) can assert it against hand-built
 * frames of both shapes (mis-stamped and correctly typed).
 *
 * Contract-side sources for the refusal texts: name-registry l.141/l.147,
 * thread-shard l.421 ("post name `x` != claimed `y`").
 */
import { ByteBuffer } from "flatbuffers";
import {
  HostResponse,
  HostResponseType,
  Error as FbsError,
} from "@freenetorg/freenet-stdlib/host-response";

/** A refusal as the node reports it, with the node's framing parsed off. */
export interface Refusal {
  /** The request class the node named: "update", "put", "get", … */
  op: string | null;
  /** The contract instance the node named (base58), when it named one. */
  contractId: string | null;
  /** The node's message with the framing removed — the part worth showing. */
  reason: string;
  /** The full raw message, for logs. */
  raw: string;
}

/**
 * Decode a host frame as a REFUSAL, or null when it is not one.
 *
 * Only frames whose union type is `Error`, `Ok` or `NONE` are candidates:
 * those are the shapes an error payload can be hiding in (the node stamps
 * `Ok`; a fixed stdlib would stamp `Error`; `NONE` covers a payload-only
 * frame). A `ContractResponse` frame carries a different table layout, so it
 * is never read as an error — a success frame must not be mistaken for a
 * refusal.
 */
export function decodeRefusalFrame(frame: Uint8Array): Refusal | null {
  if (frame.length === 0) return null;
  let unionType: number;
  let msg: string | null;
  try {
    const bb = new ByteBuffer(frame);
    const response = HostResponse.getRootAsHostResponse(bb);
    unionType = response.responseType();
    if (
      unionType !== HostResponseType.Error &&
      unionType !== HostResponseType.Ok &&
      unionType !== HostResponseType.NONE
    ) {
      return null;
    }
    // The union offset lives in the frame even when the discriminant is
    // wrong, so read the payload as an Error table whatever it claims to be.
    const payload = response.response(new FbsError()) as unknown as
      | { msg?: () => string | null }
      | null;
    msg = payload && typeof payload.msg === "function" ? payload.msg() : null;
  } catch {
    return null; // not a host frame we understand — the stdlib owns it
  }
  if (typeof msg !== "string" || msg.length === 0) return null;
  // A real `Ok` frame also carries a msg string (the generated code makes the
  // field required), so the discriminant alone would turn every Ok into a
  // refusal. Only the mis-stamped case needs the extra guard: accept an
  // Ok-stamped payload only when its text is unmistakably the host's error
  // framing. A correctly typed Error frame is taken as-is.
  if (unionType !== HostResponseType.Error && !looksLikeHostError(msg)) return null;
  return parseRefusalMessage(msg);
}

/** Is this the host's own error framing rather than a benign `Ok` message?
 *
 *  Measured shapes (probe_refusal_frame.mts):
 *    "client error: update error for contract <b58>, reason: <contract's Err>"
 *  The node's `ClientError: Display` prefixes "client error:"; the per-op
 *  framing names the contract. Both anchored forms are accepted, nothing else.
 */
export function looksLikeHostError(msg: string): boolean {
  return /^client error:/i.test(msg) || / error for contract [1-9A-HJ-NP-Za-km-z]+[,:]/.test(msg);
}

/**
 * Does this refusal settle the update in flight against `instanceB58`?
 *
 * Two things must line up, and both are checked here rather than at the call
 * site: the instance the node named, and the REQUEST CLASS. An `op`-blind match
 * on the instance alone would settle a delivered update with the text of some
 * other request class's refusal the moment a same-instance GET or subscribe can
 * be refused (no such path exists today — main-socket reads are index/registry
 * only and subscribes were retired — but the attribution must not depend on
 * that staying true).
 *
 * A refusal the node worded differently parses with `op: null`, so it does not
 * settle anything: the 30 s path stands and the frame is logged whole. Never
 * guess an attribution from a bare instance id.
 */
export function settlesUpdate(refusal: Refusal, instanceB58: string): boolean {
  return refusal.op === "update" && refusal.contractId === instanceB58;
}

/**
 * Split the node's error text into its parts. The update path synthesises
 *
 *   "client error: update error for contract <b58>, reason: <contract's Err>"
 *
 * (freenet-core: client_events.rs `report_op_init_error` for init failures,
 * update/op_ctx_task.rs `deliver_outcome` for the driver's terminal reply).
 * A future host may word it differently, so anything unparsed keeps the whole
 * message as the reason — never drop the text.
 */
export function parseRefusalMessage(raw: string): Refusal {
  const m = raw.match(/^(?:client error: )?(\w+) error for contract ([1-9A-HJ-NP-Za-km-z]+), reason: ([\s\S]+)$/);
  if (m) return { op: m[1], contractId: m[2], reason: m[3].trim(), raw };
  return { op: null, contractId: null, reason: raw.trim(), raw };
}
