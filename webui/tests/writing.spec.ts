import type { FrameLocator, Page } from "@playwright/test";
import { button, expect, inside, login, test, url } from "./board";

const pictures = "../../tools/pictures";
const field = (app: FrameLocator, name: string) => app.locator(".compose").getByLabel(name, { exact: true });
const alert = (app: FrameLocator) => app.locator(".compose").getByRole("alert");
const unique = (what: string) => `${what} ${Date.now()} ${Math.random()}`;

async function open(app: FrameLocator, number: number) {
  await app.locator("article").nth(number).locator("h2 a").click();
  await expect(app.locator("article.post").first()).toBeVisible();
}

async function start(app: FrameLocator, title: string) {
  await app.getByRole("link", { name: "front page" }).click();
  await app.getByRole("link", { name: "+ new thread" }).click();
  await field(app, "Title").fill(title);
  await field(app, "books").check();
  await field(app, "Text").fill("The first post.");
}

/** The same page, as the other node shows it. */
async function elsewhere(page: Page) {
  const other = await page.context().newPage();
  await other.goto(page.url().replace(":7572/", ":7571/"));
  return inside(other);
}

test("only members see the form, and nobody in a closed thread", async ({ app }) => {
  await expect(app.locator("article").first()).toBeVisible();
  await expect(app.getByRole("link", { name: "+ new thread" })).toHaveCount(0);
  await app.getByRole("link", { name: "What did you repair this winter?" }).first().click();
  await expect(app.locator("article.post").first()).toBeVisible();
  await expect(app.locator(".compose")).toHaveCount(0);
  await login(app);
  await expect(app.locator(".compose")).toBeVisible();
  await app.getByRole("link", { name: "front page" }).click();
  await app.getByRole("link", { name: "Maps drawn by hand" }).first().click();
  await expect(app.getByText("This thread is closed.")).toBeVisible();
  await expect(app.locator(".compose")).toHaveCount(0);
  await expect(button(app, "reply")).toHaveCount(0);
});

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
  await expect(app.locator("article .reply", { hasText: text })).toBeVisible();
});

test("a new thread is on the front page, on its tag pages and in the archive", async ({ page, app }) => {
  await login(app);
  const title = unique("A new thread");
  await start(app, title);
  await field(app, "craft").check();
  await field(app, "File").setInputFiles(`${pictures}/video.webm`);
  await expect(app.locator(".compose").getByAltText("Preview")).toBeVisible();
  await button(app, "Send").click();
  await expect(app.locator("h1")).toHaveText(title);
  await app.locator("article.post img").hover();
  await expect(app.locator("video.hover")).toBeVisible();
  const other = await elsewhere(page);
  await expect(other.locator("h1")).toHaveText(title);

  await app.getByRole("link", { name: "front page" }).click();
  const row = app.locator("article", { hasText: title });
  await expect(row).toBeVisible();
  await expect(row.locator(".tags")).toHaveText("/ books / craft /");
  const all = app.locator("main > nav").last();
  for (const list of ["books", "craft", "archive"]) {
    await (list === "archive" ? app.locator("header") : all).getByRole("link", { name: list }).click();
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

test("what is written stays while the member looks around, and log out clears it", async ({ app }) => {
  await login(app);
  await start(app, "Not sent");
  await field(app, "Name").fill("Capital");
  await button(app, "Send").click();
  await expect(alert(app)).toContainText("A name has at most 24 characters");
  await app.getByRole("link", { name: "front page" }).click();
  await app.getByRole("link", { name: "+ new thread" }).click();
  await expect(field(app, "Title")).toHaveValue("Not sent");
  await expect(field(app, "books")).toBeChecked();
  await expect(field(app, "Text")).toHaveValue("The first post.");
  await button(app, "Log out").click();
  await expect(app.locator(".compose")).toHaveCount(0);
  await login(app);
  await expect(field(app, "Title")).toHaveValue("");
  await expect(field(app, "Text")).toHaveValue("");
});

test("sending again after a failure does not make a second post", async ({ page, app }) => {
  await page.route("**/index.wasm", (route) => route.abort());
  await login(app);
  const title = unique("Sent twice");
  await start(app, title);
  // The thread arrives, but then the page of the archive cannot be made.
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
