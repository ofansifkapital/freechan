/**
 * Media packaging (ADR 0034, WP1) — client-side bundle builder for the
 * freechan-media-contract.
 *
 * The media contract is framing-only (commit 515c97c): params = BLAKE3 of
 * the compressed payload; no in-contract tar/xz/AVIF parsing. This module
 * is the client's half of the deal:
 *
 *   packMediaBundle(image)  -> {state, params}  for the PUT (putMediaContract)
 *   mediaKeyFor(image)      -> b58 key          for <img src> URLs
 *
 * xz: `lzma-wasm` (WASM build of Rust xz, last verified 2026-09-22) —
 * output verified byte-compatible with liblzma (the gateway's decoder)
 * and xz2 (the contract test suite's packer). Pure-JS xz implementations
 * either don't exist or don't ship a compressor; native bindings
 * (lzma-native) don't work in a browser.
 *
 * The bundle framing is mirrored from freenet-core server/app_packaging.rs
 * via the contract's WebApp::try_from: [metadata_len u64 BE][metadata]
 * [web_len u64 BE][xz tar] with metadata = b"0" (the app-namespace tag
 * upstream website contracts use; the gateway's unpack ignores it for
 * single-file payloads).
 */
import { blake3 } from "@noble/hashes/blake3.js";
import bs58 from "bs58";
import { compress, initWasm } from "lzma-wasm";

export const IMAGE_ENTRY_NAME = "image.avif";
/**
 * The per-image cap, and the ONLY hard one: the media contract rejects a
 * compressed payload larger than this (MAX_PAYLOAD_SIZE in
 * contracts/freechan-media-contract/src/lib.rs; ADR 0034 D5 = 4 MB,
 * "set once and forget it"). The contract is frozen at mint — do not
 * change this to chase a client-side number.
 */
export const MAX_PAYLOAD_SIZE = 4 * 1024 * 1024;
/** USTAR header block the packer writes ahead of the image bytes. */
const TAR_HEADER_BYTES = 512;
/**
 * Largest raw image whose packed payload still fits MAX_PAYLOAD_SIZE.
 *
 * DERIVED on purpose — never a second independent number. ADR 0034 D5
 * raised the per-image cap 250 KB → 4 MB; the old client-side literal
 * (250 * 1024 in main.ts + this file) never followed and refused every
 * useful animated AVIF. AVIF is already compressed, so xz gains ~0% and
 * payload ≈ image + TAR_HEADER_BYTES, i.e. a raw image of exactly
 * MAX_PAYLOAD_SIZE bytes would pack to an over-cap payload.
 *
 * This is a UX bound: packMediaBundle() still checks the packed payload
 * against MAX_PAYLOAD_SIZE, and the contract is the hard backstop.
 */
export const MAX_IMAGE_BYTES = MAX_PAYLOAD_SIZE - TAR_HEADER_BYTES;
/** MAX_IMAGE_BYTES in human units for user-facing messages ("4 MB"). */
export const MAX_IMAGE_LABEL = `${Math.floor(MAX_PAYLOAD_SIZE / (1024 * 1024))} MB`;

/**
 * The ONE client-side size predicate — the compose attach gate, the
 * submit/reply pre-checks and the packer all call this, so the cap cannot
 * drift between surfaces again (it did: a 250 KB literal in main.ts and a
 * second one here outlived the ADR 0034 D5 raise to 4 MB).
 *
 * Returns null when the raw image fits, else the user-facing reason
 * (human units for the cap, the file's real byte count for the file).
 */
export function imageTooLargeMessage(rawBytes: number): string | null {
  if (rawBytes <= MAX_IMAGE_BYTES) return null;
  return `Image too large: ${rawBytes.toLocaleString()} bytes (max ${MAX_IMAGE_LABEL})`;
}

/**
 * KEY vs HASH — the two 32-byte commitments, don't conflate them (ADR 0034
 * amendment, 2026-09-22):
 *
 * - **media_key = BLAKE3(xz payload)** — the contract params / instance
 *   address. The contract verifies content-to-address binding over the
 *   *compressed* payload because the framing-only contract never
 *   decompresses; the gateway forces the payload to be an xz tar (it
 *   unpacks before serving), so the inner image bytes are unreachable to
 *   the contract without in-contract xz — the exact custom code this
 *   design deletes. Consequence: the key does NOT derive from the raw
 *   image bytes, so the post carries the key explicitly (signed).
 * - **image_hash = BLAKE3(AVIF bytes)** — the integrity commitment. The
 *   viewer hashes the fetched bytes against this before rendering.
 *
 * Both ride in the post, both covered by the post's signature.
 */

let wasmReady: Promise<void> | null = null;
function ensureWasm(): Promise<void> {
  if (!wasmReady) wasmReady = initWasm();
  return wasmReady;
}

/** Build the tar of exactly one regular file `image.avif`. */
function packTar(image: Uint8Array): Uint8Array {
  // USTAR header: 512-byte header + payload padded to a 512 boundary.
  const blocks = Math.ceil(image.length / 512);
  const out = new Uint8Array(512 + blocks * 512);
  out.set(image, 512);
  const name = new TextEncoder().encode(IMAGE_ENTRY_NAME);
  out.set(name, 0); // name[0..100]
  out.set(new TextEncoder().encode("0000644\0"), 100); // mode
  out.set(new TextEncoder().encode("0000000\0"), 108); // uid
  out.set(new TextEncoder().encode("0000000\0"), 116); // gid
  out.set(
    new TextEncoder().encode(image.length.toString(8).padStart(11, "0") + "\0"),
    124,
  ); // size
  out.set(new TextEncoder().encode("00000000000\0"), 136); // mtime
  out.set(new TextEncoder().encode("        "), 148); // checksum blank
  out[156] = 0x30; // typeflag '0' = regular file
  out.set(new TextEncoder().encode("ustar\0"), 257);
  out.set(new TextEncoder().encode("00"), 263);
  let sum = 0;
  for (const b of out.subarray(0, 512)) sum += b;
  out.set(new TextEncoder().encode(sum.toString(8).padStart(6, "0") + "\0 "), 148);
  return out;
}

/** xz-compress (the gateway's webapp framing expects xz). */
function xzCompress(data: Uint8Array): Uint8Array {
  // lzma-wasm compress() is sync after initWasm; signature (data) ->
  // Uint8Array with default preset 6 — matching the contract tests' xz2
  // XzEncoder preset 6.
  return compress(data);
}

/** WebApp framing: [metadata_len u64 BE][metadata][web_len u64 BE][web]. */
function frameWebApp(metadata: Uint8Array, web: Uint8Array): Uint8Array {
  const out = new Uint8Array(8 + metadata.length + 8 + web.length);
  const view = new DataView(out.buffer);
  view.setBigUint64(0, BigInt(metadata.length), false);
  out.set(metadata, 8);
  const webStart = 8 + metadata.length;
  view.setBigUint64(webStart, BigInt(web.length), false);
  out.set(web, webStart + 8);
  return out;
}

export interface PackedMedia {
  /** Full contract state: WebApp-framed bundle. */
  state: Uint8Array;
  /** 32-byte BLAKE3 of the compressed payload — the contract parameters. */
  params: Uint8Array;
  /** b58 of params — the contract instance key as used in URLs. */
  keyB58: string;
  /** b58 of BLAKE3(image bytes) — the display-integrity commitment. */
  imageHashB58: string;
}

/**
 * Pack an image into a media-contract bundle and derive its address.
 * Throws on over-size or non-AVIF input (client-side gate; the contract
 * itself is framing-only and would accept these — we don't upload junk).
 */
export async function packMediaBundle(image: Uint8Array): Promise<PackedMedia> {
  if (image.length === 0) throw new Error("empty image");
  const tooLarge = imageTooLargeMessage(image.length);
  if (tooLarge) throw new Error(tooLarge);
  // AVIF gate (moved from the contract to the client + viewer, ADR 0034
  // D5 as amended): check the ftyp brand box. Major brand at bytes 4..8.
  const brand = new TextDecoder()
    .decode(image.subarray(8, 12))
    .toLowerCase();
  if (
    image.length < 12 ||
    new TextDecoder().decode(image.subarray(4, 8)) !== "ftyp" ||
    !(brand.startsWith("avi") || brand.startsWith("mif") || brand.startsWith("heic"))
  ) {
    throw new Error("not an AVIF file (no ftyp/avif brand)");
  }
  await ensureWasm();
  const tar = packTar(image);
  const payload = xzCompress(tar);
  if (payload.length > MAX_PAYLOAD_SIZE) {
    throw new Error(
      `packed payload too large: ${payload.length} bytes (max ${MAX_PAYLOAD_SIZE} bytes)`,
    );
  }
  const metadata = new TextEncoder().encode("0");
  const state = frameWebApp(metadata, payload);
  const params = blake3(payload);
  const imageHash = blake3(image);
  return {
    state,
    params,
    keyB58: bs58.encode(params),
    imageHashB58: bs58.encode(imageHash),
  };
}

/**
 * The URL path the gateway serves this image at, given its key.
 * Same-origin when the board itself is served by the gateway.
 */
export function mediaUrl(keyB58: string): string {
  return `/v1/contract/web/${keyB58}/${IMAGE_ENTRY_NAME}`;
}

/**
 * Verify fetched media bytes against a post's author-signed image_hash
 * before rendering (ADR 0034 D5, viewer-side integrity). Returns null on
 * mismatch — the render path shows the unavailable placeholder.
 */
export async function verifyMediaBytes(
  bytes: Uint8Array,
  imageHashB58: string,
): Promise<Uint8Array | null> {
  const expected = bs58.decode(imageHashB58);
  if (expected.length !== 32) return null;
  if (blake3(bytes).every((b, i) => b === expected[i])) return bytes;
  return null;
}
