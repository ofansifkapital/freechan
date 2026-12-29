import type { FrameLocator, Page } from "@playwright/test";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { back, button, expect, field, folder, inside, kept, links, login, logout, start, test, url } from "./board";

// All move the same board.
test.describe.configure({ mode: "default" });

const novels = "Reading thread: long novels";
const script = "../../tools/test-board.sh";
const banner = (app: FrameLocator) => app.getByRole("region", { name: "New version" });
const build = (app: FrameLocator) => app.locator("#board").getAttribute("data-build");

/** Opens a thread that no other test writes to. */
async function visit(app: FrameLocator) {
  await app.getByRole("link", { name: "front page" }).click();
  await app.locator(`h2 a[href="${links[1]}"]`).click();
  await expect(app.locator("article.post").first()).toBeVisible();
}

/** At the other node, because all tabs at one node share the login. */
async function open(page: Page) {
  const other = await page.context().newPage();
  await other.goto(url.replace(":7572/", ":7571/"));
  return inside(other);
}

/** A page that knows nothing of the older boxes, so it shows what the new ones hold. */
async function onlyNew(page: Page, link: string) {
  const other = await page.context().newPage();
  await other.addInitScript(() =>
    // Before the program of the page starts.
    document.addEventListener("readystatechange", () => {
      const board = document.getElementById("board");
      if (board) board.textContent = board.textContent!.replace(/"earlier":\[[^\]]*\]/, '"earlier":[]');
    }),
  );
  await other.goto(url + link);
  await expect(inside(other).locator("main article, main .note").first()).toBeVisible();
  await expect(inside(other).getByText("Loading")).toHaveCount(0, { timeout: 90_000 });
  const text = await inside(other).locator("main").innerText();
  await other.close();
  return text;
}

test("a board moves to new contracts with all its posts", async ({ page, app }) => {
  test.setTimeout(240_000);
  await logout(app);
  const threads = 40;
  await expect(app.locator("article")).toHaveCount(threads);
  const second = async () =>
    (await app.locator("article").nth(1).innerText()).replace(/\d+\w+ ago|just now/g, "");
  // The votes and the pictures come a moment after the list.
  let before = "";
  await expect(async () => {
    const last = before;
    before = await second();
    expect(before).toBe(last);
  }).toPass({ intervals: [1000] });
  await visit(app);
  const posts = await app.locator("article.post").count();
  const thread = `#${page.url().split("#")[1]}`;
  const pages = kept();
  await button(app, "Keep").click();
  await expect(button(app, "Kept")).toBeVisible();
  // Its only picture belongs to the hidden post, and is not kept.
  await expect.poll(() => kept().length).toBe(pages.length + 1);
  const mine = kept().filter((box) => !pages.includes(box));
  const old = await build(app);
  const member = await open(page);
  await login(member);
  await visit(member);
  await expect(button(member, "Send")).toBeVisible();
  // Only the page in front is visible to its reader.
  await page.bringToFront();

  await promisify(execFile)(script, ["move", folder]);

  // A reader's page loads the new version by itself, and stays where it was.
  await expect(banner(app)).toContainText("Loading it in", { timeout: 70_000 });
  await expect(app.locator(`#board:not([data-build="${old}"])`)).toHaveCount(1, { timeout: 30_000 });
  await expect(app.locator("h1")).toHaveText(novels);
  await expect(app.locator("article.post")).toHaveCount(posts);
  await expect(app.locator("article.post").nth(1)).toContainText("Hidden by the admin: a test");
  // It is kept in its new box now.
  await expect(button(app, "Kept")).toBeVisible();
  await visit(app);
  await expect.poll(() => mine.filter((box) => !kept().includes(box)).length, { timeout: 40_000 }).toBe(1);
  await expect(button(app, "Kept")).toBeVisible();
  await expect(banner(app)).toHaveCount(0);
  await app.getByRole("link", { name: "front page" }).click();
  await expect(app.locator("article")).toHaveCount(threads);
  await expect(async () => expect(await second()).toBe(before)).toPass({ timeout: 20_000 });
  await expect(app.locator("main > nav").last()).toContainText("/ empty /");

  // A member may be writing, so their page only says so. It still writes to the old box.
  await expect(banner(member)).toContainText("What you are writing is lost then");
  await expect(banner(member)).not.toContainText("Loading it in");
  expect(await build(member)).toBe(old);
  const late = `A late reply ${Date.now()}`;
  await member.getByRole("textbox", { name: "Text" }).fill(late);
  await button(member, "Send").click();
  await expect(member.locator("article.wanted")).toContainText(late);

  // Whoever has the thread open next sees it, and carries it.
  await visit(app);
  await expect(app.locator("article.post").filter({ hasText: late })).toHaveCount(1);
  await expect(async () => expect(await onlyNew(page, thread)).toContain(late)).toPass({ timeout: 30_000 });

  // The new version can write, also in a thread that nobody has opened since.
  await button(member, "Reload").click();
  await expect(member.locator(`#board:not([data-build="${old}"])`)).toHaveCount(1);
  await expect(button(member, "Log out")).toBeVisible();
  await member.getByRole("link", { name: "front page" }).click();
  await member.locator(`h2 a[href="${links[22]}"]`).click();
  const text = `After the move ${Date.now()}`;
  await member.getByRole("textbox", { name: "Text" }).fill(text);
  await button(member, "Send").click();
  await expect(member.locator("article.wanted")).toContainText(text);
  await expect(member.locator("article.post")).not.toHaveCount(1);
});

test("a page says that there is a new version, and waits when it is told to", async ({ page, app }) => {
  test.setTimeout(150_000);
  await login(app);
  await start(app, "Not sent");
  const tab = await page.context().newPage();
  await tab.goto(page.url());
  await logout(inside(tab));
  await tab.close();
  await back(page);
  await expect(button(app, "Import ID")).toBeVisible();
  await promisify(execFile)(script, ["move", folder]);
  // It does not throw away what a member wrote before another tab logged out.
  await expect(banner(app)).toContainText("What you are writing is lost then", { timeout: 70_000 });
  await login(app);
  await expect(field(app, "Text")).toHaveValue("The first post.");
  await logout(app);
  await button(app, "Not now").click({ timeout: 70_000 });
  await expect(banner(app)).toContainText("please reload");
  await expect(button(app, "Not now")).toHaveCount(0);
  const old = await build(app);
  await button(app, "Reload").click();
  await expect(app.locator(`#board:not([data-build="${old}"])`)).toHaveCount(1);
  await app.getByRole("link", { name: "front page" }).click();
  // From two moves ago.
  await app.locator("article").nth(20).locator("h2 a").click();
  await expect(app.locator("article.post").first()).toBeVisible();
});

test("a page in the background loads the new version, although browsers slow it down", async ({ page }) => {
  test.setTimeout(180_000);
  await page.addInitScript(() => {
    Object.defineProperty(document, "hidden", { get: () => true });
    // As Chromium does after some minutes, but with 10 s instead of 60.
    const soon = window.setTimeout;
    window.setTimeout = ((run: () => void, wait = 0) => soon(run, wait < 1000 ? wait : Math.max(wait, 10_000))) as typeof setTimeout;
    Math.random = () => 0;
  });
  await page.goto(url);
  const app = inside(page);
  await expect(app.locator("article").first()).toBeVisible();
  const old = await build(app);
  await promisify(execFile)(script, ["move", folder]);
  await expect(app.locator(`#board:not([data-build="${old}"])`)).toHaveCount(1, { timeout: 120_000 });
});
