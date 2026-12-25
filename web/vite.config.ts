import { defineConfig } from "vite";
import { readFileSync, existsSync } from "fs";
import { resolve } from "path";

function readFileOrDefault(filename: string, fallback: string): string {
  const filePath = resolve(__dirname, filename);
  return existsSync(filePath) ? readFileSync(filePath, "utf-8").trim() : fallback;
}

// Node WS port seam (t_13bd2fe4): dev/smoke loops may run the node on a
// per-run port (per-run throwaway-loop isolation, t_21df69a7 — concurrent
// loops cannot share :7509). SMOKE_NODE_PORT overrides; unset → 7509, so the
// nightly single-runner flow is byte-identical. Consumed TWO ways, both from
// this one constant:
//   - import.meta.env.SMOKE_NODE_PORT (envPrefix below) — reaches the UI in
//     BOTH dev (the walked smoke path) and build;
//   - the DOTTED define "window.__SMOKE_NODE_PORT__" — build-time belt only:
//     a define is never reliably substituted in dev (see conn.ts's
//     board_params note; measured again 2026-10-13 with vite ^6 — dev-serve
//     left the token unreplaced), so runtime.ts prefers import.meta.env and
//     falls back to this define.
// The /v1 media proxy target follows the same env — a per-run loop's vite
// must proxy the run's own node, not default :7509.
const NODE_PORT = Number(process.env.SMOKE_NODE_PORT ?? "") || 7509;

export default defineConfig({
  // SMOKE_* env vars reach the client alongside VITE_* (t_13bd2fe4).
  envPrefix: ["VITE_", "SMOKE_"],
  define: {
    // Contract instance ID (base58 string) — written by `cargo make get-contract-id`
    __MODEL_CONTRACT__: JSON.stringify(
      readFileOrDefault("model_code_hash.txt", "DEV_MODE_NO_CONTRACT_HASH")
    ),
    // Contract code hash (base58 string) — BLAKE3 of the WASM file
    __MODEL_CONTRACT_CODE__: JSON.stringify(
      readFileOrDefault("model_code_hash_code.txt", "")
    ),
    // Media contract code hash (base58) — BLAKE3 of freechan_media_contract.wasm
    // (ADR 0034 WP1; written by `cargo make media-code-hash`)
    __MEDIA_CONTRACT_CODE__: JSON.stringify(
      readFileOrDefault("media_code_hash.txt", "")
    ),
    // v2 board bootstrap (ADR 0037 D1): conn.ts imports board_params.json
    // DIRECTLY (vite inlines JSON imports; a define was never reliably
    // substituted in dev — see conn.ts's note).
    // DOTTED define (t_13bd2fe4): substitutes the exact expression
    // `window.__SMOKE_NODE_PORT__` in the BUILT bundle with the compile-time
    // node port (NODE_PORT above). runtime.ts reads the same value via
    // import.meta.env in dev; tsx/node contexts have neither and fall back
    // to 7509 there.
    "window.__SMOKE_NODE_PORT__": JSON.stringify(NODE_PORT),
  },
  // CRITICAL: relative base path for sandboxed iframe serving
  base: "./",
  build: {
    outDir: "dist",
    emptyOutDir: true,
  },
  server: {
    port: 8082,
    // Media render fetches are same-origin paths (/v1/contract/web/{key}/
    // image.avif) — in dev the UI is vite-served but the node's ws-api
    // listener (:7509) serves that path. Proxy it, or every image render
    // gets vite's SPA fallback (index.html, HTTP 200) and fails hash
    // verification ("media failed verification") while the media PUT
    // itself succeeds. Same gap the smoke tier's config carries; found by
    // the test machine seal 2026-10-02 (first image post rendered unverified).
    proxy: {
      "/v1": {
        // Same SMOKE_NODE_PORT override (t_13bd2fe4): a per-run loop's vite
        // must proxy the run's own node, not :7509's default. Unset → 7509.
        target: `http://127.0.0.1:${NODE_PORT}`,
        changeOrigin: true,
      },
    },
  },
});
