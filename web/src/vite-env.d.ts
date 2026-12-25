declare const __MODEL_CONTRACT__: string;
declare const __MODEL_CONTRACT_CODE__: string;
declare const __MEDIA_CONTRACT_CODE__: string;
// v2 board bootstrap (ADR 0037 D1): conn.ts imports web/board_params.json
// directly — no build-time define for it anymore.

// t_13bd2fe4: per-run smoke node port — web/vite.config.ts exposes SMOKE_*
// env vars alongside VITE_* (envPrefix), so the throwaway loop's vite can
// hand the UI its own node port (dev AND build paths).
interface ImportMetaEnv {
  readonly SMOKE_NODE_PORT?: string;
}
interface ImportMeta {
  readonly env: ImportMetaEnv;
}
