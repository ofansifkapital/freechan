// Opens the test board of `tools/test-board.sh start $BOARD 90` as a member does: in a real
// browser, inside Freenet's page wrapper, from the node that did not make the board.
import { test as base, type FrameLocator, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";

export const folder = process.env.BOARD ?? "";
const address = readFileSync(`${folder}/address`, "utf8").trim();
export const motto: string = JSON.parse(readFileSync(`${folder}/board.json`, "utf8")).motto;
export const url = `http://127.0.0.1:7572/v1/contract/web/${address}/`;

/** The link of each thread, from 0 on. */
export const links = readFileSync(`${folder}/links`, "utf8").split("\n");

export const inside = (page: Page): FrameLocator => page.frameLocator("iframe#app");

export const key = readFileSync(`${folder}/member.key`, "utf8");
export const button = (app: FrameLocator, name: string) => app.getByRole("button", { name, exact: true });
export const box = (app: FrameLocator) => app.getByRole("textbox", { name: "SkeletonKey" });

export async function login(app: FrameLocator, text = key) {
  await button(app, "Import ID").click();
  await box(app).fill(text);
  await button(app, "Import").click();
}

/** The app, open on the front page. Errors in the browser fail the test. */
export const test = base.extend<{ app: FrameLocator }>({
  app: async ({ page }, use) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(String(error)));
    await page.goto(url);
    await use(inside(page));
    base.expect(errors).toEqual([]);
  },
});
export { expect } from "@playwright/test";
