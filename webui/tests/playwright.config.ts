import { defineConfig } from "@playwright/test";

// `writing.spec.ts` and `live.spec.ts` add to the board, and the others count what is on it: a
// board is good for one whole run. `node.spec.ts` restarts the node and `move.spec.ts` moves the board, so they run
// alone, after the others.
export default defineConfig({
  timeout: 60_000,
  expect: { timeout: 20_000 },
  fullyParallel: true,
  workers: 3,
  reporter: "list",
  use: { viewport: { width: 1000, height: 800 } },
  projects: [
    { name: "reading", testIgnore: ["writing.spec.ts", "live.spec.ts", "node.spec.ts", "move.spec.ts"] },
    { name: "writing", testMatch: ["writing.spec.ts", "live.spec.ts"], dependencies: ["reading"] },
    { name: "node", testMatch: "node.spec.ts", dependencies: ["writing"] },
    { name: "move", testMatch: "move.spec.ts", dependencies: ["node"] },
  ],
});
