import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { button, expect, folder, login, test } from "./board";

test("the page recovers by itself when the node restarts", async ({ page, app }) => {
  await login(app);
  const title = "Reading thread: long novels";
  // There its place never changes.
  await app.getByRole("link", { name: "Archive" }).click();
  await app.getByRole("link", { name: title }).first().click();
  await expect(app.locator("article.post").nth(7)).toBeVisible();
  const restarted = promisify(execFile)("../../tools/test-board.sh", ["restart", folder]);
  await expect(app.getByRole("status")).toContainText("No connection to Freenet");
  await restarted;
  await expect(app.getByRole("status")).toHaveCount(0);
  // It is still in the same thread, and can open another.
  await expect(app.locator("h1")).toHaveText(title);
  await app.getByRole("link", { name: "front page" }).click();
  await app.getByRole("link", { name: "Maps drawn by hand" }).first().click();
  await expect(app.locator("article.post").nth(1)).toBeVisible();
  // The key is still there.
  await page.reload();
  await expect(button(app, "Log out")).toBeVisible();
});
