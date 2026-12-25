import { defineConfig } from "@playwright/test";

// `node.spec.ts` restarts the node, so it runs alone, after the others.
export default defineConfig({
  timeout: 60_000,
  expect: { timeout: 20_000 },
  fullyParallel: true,
  workers: 3,
  reporter: "list",
  use: { viewport: { width: 1000, height: 800 } },
  projects: [
    { name: "reading", testMatch: "reading.spec.ts" },
    { name: "node", testMatch: "node.spec.ts", dependencies: ["reading"] },
  ],
});
