import { defineConfig } from "@playwright/test";

const writing = ["writing.spec.ts", "voting.spec.ts"];
const rest = ["login.spec.ts", "live.spec.ts", "node.spec.ts", "move.spec.ts"];

// Those of `writing` add to the board, and the others count what is on it: a board is good for one
// whole run. The login belongs to the node, so nobody logs in before `login`, and in `live` a member logs in
// at the other node too. `node.spec.ts` restarts the node and `move.spec.ts` moves the board, so they run alone,
// after the others.
export default defineConfig({
  timeout: 60_000,
  expect: { timeout: 20_000 },
  fullyParallel: true,
  workers: 3,
  reporter: "list",
  use: { viewport: { width: 1000, height: 800 } },
  projects: [
    { name: "reading", testIgnore: [...writing, ...rest] },
    { name: "login", testMatch: "login.spec.ts", dependencies: ["reading"] },
    { name: "writing", testMatch: writing, dependencies: ["login"] },
    { name: "live", testMatch: "live.spec.ts", dependencies: ["writing"] },
    { name: "node", testMatch: "node.spec.ts", dependencies: ["live"] },
    { name: "move", testMatch: "move.spec.ts", dependencies: ["node"] },
  ],
});
