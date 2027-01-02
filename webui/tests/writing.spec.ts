import type { FrameLocator, Page } from "@playwright/test";
import { button, expect, field, inside, links, login, start, test, url } from "./board";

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

test("a link to a file on Freenet can be posted", async ({ app }) => {
  await login(app);
  await expect(app.locator("article")).toHaveCount(40);
  // What a board does not show goes out as a link.
  const forbidden = (await app.locator("article a.file", { hasText: "forbidden" }).first().getAttribute("title"))!;
  await app.locator("h2 a", { hasText: "What did you repair this winter?" }).first().click();
  const allowed = (await app.locator("article.post a", { hasText: "freenet:" }).first().getAttribute("title"))!;
  await app.getByRole("link", { name: "front page" }).click();
  await open(app, 17);
  await field(app, "Link to a file").fill("https://example.org/image.avif");
  await button(app, "Add").click();
  await expect(alert(app)).toContainText("not a link to a file on Freenet");
  for (const [link, image] of [[allowed, 1], [forbidden, 0]] as const) {
    const text = unique("A link");
    await field(app, "Text").fill(text);
    await field(app, "Link to a file").fill(link);
    await button(app, "Add").click();
    await expect(app.locator(".picked a")).toHaveAttribute("title", link);
    await expect(app.locator(".picked img")).toHaveCount(image);
    await button(app, "Send").click();
    await expect(app.locator("article.wanted")).toContainText(text);
    await expect(app.locator("article.wanted .meta a", { hasText: "freenet:" })).toHaveCount(1);
    await expect(app.locator("article.wanted a.file")).toHaveCount(1 - image);
    await expect(app.locator("article.wanted img")).toHaveCount(image);
  }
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
