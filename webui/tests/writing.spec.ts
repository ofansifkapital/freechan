import type { FrameLocator, Page } from "@playwright/test";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { boxOnly, button, expect, field, folder, inside, links, login, start, test, url } from "./board";

const pictures = "../../tools/pictures";
const alert = (app: FrameLocator) => app.locator(".compose").getByRole("alert");
const unique = (what: string) => `${what} ${Date.now()} ${Math.random()}`;

/** What the form says while it sends, until the post is there. */
async function sending(app: FrameLocator) {
  const form = app.locator(".compose");
  await form.evaluate((form) => {
    const said: string[] = ((window as any).said = []);
    new MutationObserver(() => {
      const now = form.querySelector("[role=status]")?.textContent;
      if (now && now !== said.at(-1)) said.push(now);
    }).observe(form, { childList: true, characterData: true, subtree: true });
  });
  await button(app, "Send").click();
  await expect(app.locator("article.wanted")).toBeVisible();
  return app.locator("body").evaluate(() => (window as any).said as string[]);
}

async function open(app: FrameLocator, number: number) {
  await app.locator("article").nth(number).locator("h2 a").click();
  await expect(app.locator("article.post").first()).toBeVisible();
}

/** The same page, as the other node shows it. */
async function elsewhere(page: Page) {
  const other = await page.context().newPage();
  await other.goto(page.url().replace(":7572/", ":7571/"));
  return inside(other);
}

test("a reply arrives with its quote, name and picture, also on the other node", async ({ page, app }) => {
  await login(app);
  await open(app, 13);
  // The name of the last post is there already.
  await expect(field(app, "Name")).toHaveValue("first_member");
  await field(app, "Name").fill("another_name");
  const first = app.locator("main article.post").first();
  await button(app, "reply").first().click();
  await expect(field(app, "Text")).toBeFocused();
  await expect(field(app, "Text")).toHaveValue(/^>>[0-9a-f]{16}\n$/);
  const text = unique("An answer");
  await field(app, "Text").press("Control+End");
  await field(app, "Text").pressSequentially(text);
  await field(app, "File").setInputFiles(`${pictures}/moving.avif`);
  await expect(app.locator(".compose").getByAltText("Preview")).toBeVisible();
  await button(app, "Send").click();

  const mine = app.locator("article.wanted");
  await expect(mine).toContainText(text);
  await expect(mine).toBeInViewport();
  await expect(mine.locator(".by")).toHaveText(/^another_name \(\w+\.\w{6}\)$/);
  await expect(mine.locator("img.thumb")).toBeVisible();
  await expect(first).toContainText("referenced by:");
  await expect(field(app, "Text")).toHaveValue("");

  const other = await elsewhere(page);
  await expect(other.locator("article.wanted")).toContainText(text);
  await other.locator("article.wanted img").hover();
  await expect(other.locator("img.hover")).not.toHaveClass(/loading/);

  await app.getByRole("link", { name: "front page" }).click();
  await expect(app.locator("article .reply", { hasText: text })).toContainText(/>>[0-9a-f]{8}\s/);
});

test("a reply takes along what is selected in its post, and nothing of the posts around it", async ({ page, app }) => {
  await login(app);
  await page.goto(url + links[1]);
  const posts = app.locator("main article.post");
  const [before, answer] = [posts.nth(2), posts.nth(3)];
  await expect(answer.locator(".text p")).toHaveCount(3);
  const reply = (post: typeof answer) => post.getByRole("button", { name: "reply", exact: true });
  const number = (post: typeof answer) => post.getAttribute("id");
  const text = field(app, "Text");

  // With the mouse, and across the end of the post.
  await answer.locator(".text p").nth(2).dblclick({ position: { x: 5, y: 8 } });
  await reply(answer).click();
  await expect(text).toHaveValue(`>>${await number(answer)}\n> An\n`);
  await answer.scrollIntoViewIfNeeded();
  const from = (await before.locator(".text p").first().boundingBox())!;
  const to = (await answer.locator(".text p").nth(1).boundingBox())!;
  await page.mouse.move(from.x + from.width - 2, from.y + 8);
  await page.mouse.down();
  await page.mouse.move(to.x + to.width - 2, to.y + 8, { steps: 5 });
  await page.mouse.up();
  await reply(answer).click();
  // The page shows 8 characters of the number. Someone can make another post that starts with the same.
  await expect(text).toHaveValue(`>>${await number(answer)}\n> An\n>>${await number(answer)}\n> >>${await number(before)}\n> > a quote\n`);

  // Selected in another post: only the number, as without a selection.
  await text.fill("");
  await answer.locator(".text p").nth(2).dblclick({ position: { x: 5, y: 8 } });
  await reply(posts.first()).click();
  await expect(text).toHaveValue(`>>${await number(posts.first())}\n`);
  await text.fill("");
});

test("a new thread is on the front page and on its tag pages", async ({ page, app }) => {
  await login(app);
  const title = unique("A new thread");
  await start(app, title);
  await field(app, "craft").check();
  await field(app, "File").setInputFiles(`${pictures}/video.webm`);
  await expect(app.locator(".compose").getByAltText("Preview")).toBeVisible();
  expect(await sending(app)).toEqual(["Sending the file ...", "Sending the post ..."]);
  await expect(app.locator("h1")).toHaveText(title);
  await field(app, "Text").fill("Without a file");
  expect(await sending(app)).toEqual(["Sending the post ..."]);
  await app.locator("article.post img").hover();
  await expect(app.locator("video.hover")).toBeVisible();
  const other = await elsewhere(page);
  await expect(other.locator("h1")).toHaveText(title);

  await app.getByRole("link", { name: "front page" }).click();
  const row = app.locator("article", { hasText: title });
  await expect(row).toBeVisible();
  await expect(row.locator(".tags")).toHaveText("/ books / craft /");
  const all = app.locator("main > nav").last();
  for (const list of ["books", "craft"]) {
    await all.getByRole("link", { name: list }).click();
    await expect(app.locator("h1")).toContainText(list);
    await expect(row).toBeVisible();
  }
});

test("the next visit of a member fills their box, without opening their page", async ({ page, app }) => {
  await login(app);
  await start(app, "For the album");
  await button(app, "Send").click();
  await expect(app.locator("article.wanted")).toBeVisible();
  const own = app.locator("article.post").first().getByRole("link").filter({ has: app.locator(".by") });
  const link = (await own.getAttribute("href"))!;
  await app.getByRole("link", { name: "front page" }).click();
  await page.reload();
  await expect(app.locator("article").first()).toBeVisible();
  await expect(async () => expect(await boxOnly(page, link)).toContain("For the album")).toPass({ timeout: 30_000 });
});

test("a file that is not allowed is refused, with the reason", async ({ app }) => {
  await login(app);
  await open(app, 13);
  await field(app, "Text").fill("Look at this");
  const large = { name: "large.avif", mimeType: "image/avif", buffer: Buffer.alloc(4 * 1024 * 1024 + 1) };
  const broken = Buffer.from("\0\0\0\x14ftypavif\0\0\0\0avif and nothing more");
  for (const [file, why] of [
    [`${pictures}/forbidden.webm`, 'This video uses "V_VP9"'],
    [`${pictures}/preview.webp`, "neither an AVIF image nor a WebM video"],
    [large, "The limit is 4 MB"],
    [{ name: "broken.avif", mimeType: "image/avif", buffer: broken }, "cannot show this file"],
  ] as const) {
    await field(app, "File").setInputFiles(file);
    await expect(alert(app)).toContainText(why);
    await expect(app.locator(".picked")).toHaveCount(0);
  }
  await field(app, "File").setInputFiles(`${pictures}/1.avif`);
  await expect(app.locator(".picked img")).toBeVisible();
  await expect(alert(app)).toHaveCount(0);
  await button(app, "Remove the file").click();
  await expect(app.locator(".picked")).toHaveCount(0);
  await expect(field(app, "Text")).toHaveValue("Look at this");
});

test("sending again after a failure does not make a second post", async ({ page, app }) => {
  await page.route("**/index.wasm", (route) => route.abort());
  await login(app);
  const title = unique("Sent twice");
  await start(app, title);
  // The thread arrives, but then the page of the tag cannot be made.
  await field(app, "empty").check();
  await button(app, "Send").click();
  await expect(alert(app)).toContainText("Your post is in the thread, but not on every page yet.");
  // It cannot change any more, unless the member asks for it.
  for (const name of ["Name", "Title", "Text"]) await expect(field(app, name)).toBeDisabled();
  await expect(button(app, "Change it")).toBeVisible();
  await page.unroute("**/index.wasm");
  await button(app, "Try again").click();
  await expect(app.locator("h1")).toHaveText(title);
  await app.getByRole("link", { name: "front page" }).click();
  await expect(app.locator("article", { hasText: title })).toHaveCount(1);
  await app.locator("main > nav").last().getByRole("link", { name: "empty" }).click();
  await expect(app.locator("article", { hasText: title })).toHaveCount(1);
});

test("nothing is sent before the tags of the board are there", async ({ page, app }) => {
  await open(app, 21);
  // The front page is the only large box here.
  let release = () => {};
  const waiting = new Promise<void>((resolve) => (release = resolve));
  await page.routeWebSocket(/contract.command/, (socket) => {
    const node = socket.connectToServer();
    socket.onMessage((message) => node.send(message));
    node.onMessage(async (message) => {
      if (message.length >= 150_000) await waiting;
      socket.send(message);
    });
  });
  await page.reload();
  await login(app);
  const text = unique("Too early");
  await field(app, "Text").fill(text);
  await button(app, "Send").click();
  const there = await elsewhere(page);
  await expect(there.locator("article.post").first()).toBeVisible();
  await page.waitForTimeout(3_000);
  await expect(there.locator("article.post", { hasText: text })).toHaveCount(0);
  release();
  await expect(app.locator("article.wanted")).toContainText(text);
  await app.locator("main > .meta a").first().click();
  await expect(app.locator(".reply", { hasText: text })).toBeVisible();
});

test("a full thread says so, and has no form", async ({ page }) => {
  await page.goto(`${url}${links[39]}`);
  const app = inside(page);
  await login(app);
  await expect(app.getByText("This thread is full: it has 500 posts.")).toBeVisible();
  await expect(app.locator(".compose")).toHaveCount(0);
  await expect(button(app, "reply")).toHaveCount(0);
});

test("the admin hides a post that only the page of its author still shows", async ({ page, app }) => {
  await app.locator(`h2 a[href="${links[1]}"]`).click();
  await app.locator("article.post").first().locator(".by").click();
  await app.getByRole("link", { name: "replies" }).click();
  await app.getByRole("navigation", { name: "Pages" }).getByRole("link").last().click();
  const reply = app.locator(".reply", { hasText: "A forgotten reply." });
  const link = (await reply.locator("a").first().getAttribute("href"))!;
  const member = `#${page.url().split("#")[1]}`;
  const hide = (...more: string[]) =>
    promisify(execFile)("../../tools/test-board.sh", ["admin", folder, "hide", link, "a test", ...more]);
  expect(await boxOnly(page, member)).toContain("A forgotten reply.");
  await expect(hide()).rejects.toThrow("add the link of that page at the end");
  await hide(url + member);
  await expect(reply).toHaveCount(0);
  await expect(async () => expect(await boxOnly(page, member)).not.toContain("A forgotten reply.")).toPass({ timeout: 30_000 });
});
