import { defineConfig } from "@playwright/test";

// `writing.spec.ts` adds to the board, and the others count what is on it: a board is good for
// one whole run. `node.spec.ts` restarts the node, so it runs alone, after the others.
export default defineConfig({
  timeout: 60_000,
  expect: { timeout: 20_000 },
  fullyParallel: true,
  workers: 3,
  reporter: "list",
  use: { viewport: { width: 1000, height: 800 } },
  projects: [
    { name: "reading", testIgnore: ["writing.spec.ts", "node.spec.ts"] },
    { name: "writing", testMatch: "writing.spec.ts", dependencies: ["reading"] },
    { name: "node", testMatch: "node.spec.ts", dependencies: ["writing"] },
  ],
});
