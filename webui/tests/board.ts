// Opens the test board of `tools/test-board.sh start $BOARD 90` as a member does: in a real
// browser, inside Freenet's page wrapper, from the node that did not make the board.
import { expect, test as base, type FrameLocator, type Page } from "@playwright/test";
import { existsSync, readdirSync, readFileSync } from "node:fs";

export const folder = process.env.BOARD ?? "";
const address = readFileSync(`${folder}/address`, "utf8").trim();
export const { name: boardName, motto, room }: Record<"name" | "motto" | "room", string> = JSON.parse(readFileSync(`${folder}/board.json`, "utf8"));
export const url = `http://127.0.0.1:7572/v1/contract/web/${address}/`;

/** The link of each thread, from 0 on. */
export const links = readFileSync(`${folder}/links`, "utf8").split("\n");

export const inside = (page: Page): FrameLocator => page.frameLocator("iframe#app");

export const key = readFileSync(`${folder}/member.key`, "utf8");
/** The key of another member. */
export const second = readFileSync(`${folder}/second.key`, "utf8");
/** The one at the top. */
export const logo = (app: FrameLocator) => app.locator("header").getByRole("link", { name: "front page" });
export const button = (app: FrameLocator, name: string) => app.getByRole("button", { name, exact: true });
export const box = (app: FrameLocator) => app.getByRole("textbox", { name: "SkeletonKey" });

/** The login belongs to the node, so tests that run at the same time share it. */
export async function isLoggedIn(app: FrameLocator) {
  await expect(button(app, "Import ID").or(button(app, "Logout"))).toBeVisible();
  return button(app, "Logout").isVisible();
}

export async function login(app: FrameLocator, text = key) {
  if (await isLoggedIn(app)) return;
  await button(app, "Import ID").click();
  await box(app).fill(text);
  await button(app, "Import").click();
  // Another tab can log in first, and then the form is there, but behind the window.
  if (text === key) await expect(app.getByRole("dialog")).toHaveCount(0);
}

export async function logout(app: FrameLocator) {
  if (!(await isLoggedIn(app))) return;
  await button(app, "Logout").click();
  await button(app, "I have a copy, log out").click();
  await expect(button(app, "Import ID")).toBeVisible();
}

/** As when the member comes back to this tab. A browser without a screen does not say so. */
export const back = (tab: Page) =>
  tab.frames().find((f) => f.url().includes("__sandbox"))!.evaluate(() => void window.dispatchEvent(new Event("focus")));

export const field = (app: FrameLocator, name: string) => app.locator(".compose").getByLabel(name, { exact: true });

export async function start(app: FrameLocator, title: string) {
  await logo(app).click();
  await app.getByRole("link", { name: "+ new thread" }).click();
  await field(app, "Title").fill(title);
  await field(app, "books").check();
  await field(app, "Text").fill("The first post.");
}

/**
 * The boxes that this node keeps. Freenet leaves the delegate of a box that a page has let go of, but it has no
 * note any more. The settings of what keeps the login are shorter.
 */
export function kept(): string[] {
  const data = `${folder}/B/data`;
  const names = readdirSync(`${data}/delegates`).filter((file) => file.endsWith(".reg"));
  const noted = names.filter((name) => {
    const notes = `${data}/secrets/${name.replace(".reg", "")}`;
    return existsSync(notes) && readdirSync(notes, { recursive: true, withFileTypes: true }).some((f) => f.isFile());
  });
  const all = noted.map((name) => readFileSync(`${data}/delegates/${name}`));
  return all.filter((settings) => settings.length > 100).map((settings) => settings.toString("hex", 37, 69));
}

/** What a page shows that cannot find the front page, so all of it comes from the box of the member. */
export async function boxOnly(page: Page, link: string) {
  const other = await page.context().newPage();
  await other.addInitScript(() =>
    document.addEventListener("readystatechange", () => {
      const board = document.getElementById("board");
      if (!board?.textContent) return;
      const all = JSON.parse(board.textContent);
      all.contracts.index = all.contracts.thread;
      board.textContent = JSON.stringify(all);
    }),
  );
  await other.goto(url + link);
  await expect(inside(other).locator("main article, main .note").first()).toBeVisible();
  await expect(inside(other).getByText("Loading")).toHaveCount(0, { timeout: 90_000 });
  const text = await inside(other).locator("main").innerText();
  await other.close();
  return text;
}

/** The app, open on the front page. Errors in the browser fail the test. */
export const test = base.extend<{ app: FrameLocator }>({
  app: async ({ page }, use) => {
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(String(error)));
    await page.goto(url);
    await use(inside(page));
    expect(errors).toEqual([]);
  },
});
export { expect };
