import type { WebSocket } from "@playwright/test";
import { readFileSync } from "node:fs";
import { boardName, expect, inside, links, logo, motto, test, url } from "./board";

const novels = "Reading thread: long novels";
const maps = "Maps drawn by hand";

test("the front page lists the threads, the newest first", async ({ app }) => {
  await expect(app.locator("article")).toHaveCount(40);
  await expect(app.locator("h2").first()).toHaveText("What did you repair this winter?");
  const second = app.locator("article").nth(1);
  await expect(second.locator("h2")).toHaveText(novels);
  // Seven replies, one of them hidden, and the first post.
  await expect(second.locator(".meta").first()).toContainText("with 7 posts / books / craft /");
  await expect(second.locator(".reply")).toHaveCount(2);
  await expect(app.locator("main > nav").last()).toContainText("/ empty /");
});

test("one link after another opens, over the same connection", async ({ page, app }) => {
  const connections = new Set<WebSocket>();
  page.on("websocket", (socket) => {
    if (!socket.url().includes("/contract/command")) return;
    connections.add(socket);
    socket.on("close", () => connections.delete(socket));
  });
  await page.reload();
  await expect(app.getByRole("button", { name: "Import ID" })).toBeVisible();
  // Asking who is logged in takes a short one of its own.
  await expect(() => expect(connections.size).toBe(1)).toPass();
  const [first] = connections;
  for (const title of [novels, maps, novels]) {
    await app.getByRole("link", { name: title }).first().click();
    await expect(app.locator("h1")).toHaveText(title);
    await expect(app.locator("article.post").nth(1)).toBeVisible();
    await logo(app).click();
    await expect(app.locator("h1")).toHaveText(boardName);
  }
  await expect(() => expect(connections.size === 1 && connections.has(first)).toBe(true)).toPass();
  await expect(app.getByRole("status")).toHaveCount(0);
});

test("a thread shows its posts, quotes and what the admin hid", async ({ app }) => {
  await app.getByRole("link", { name: novels }).first().click();
  const posts = app.locator("article.post");
  await expect(posts).toHaveCount(8);
  await expect(posts.nth(1)).toContainText("Hidden by the admin: a test");
  await expect(posts.nth(1).locator(".text, img, video")).toHaveCount(0);
  await expect(posts.nth(1)).not.toContainText(/rude|\.avif/);
  const answer = posts.nth(3);
  await expect(answer.locator(".quote")).toHaveText("> a quote");
  await expect(posts.nth(2)).toContainText("referenced by:");
  await answer.locator(".text a").click();
  await expect(posts.nth(2)).toHaveClass(/wanted/);
});

test("a post on the front page shows in full when the mouse rests on it", async ({ page, app }) => {
  const box = app.locator("div.hover");
  const row = app.locator("article").nth(1);
  for (const text of [row.locator(".excerpt a"), row.locator(".reply > span > a").last()]) {
    const id = (await text.getAttribute("href"))!.split("/");
    await text.hover();
    await expect(box.locator(".author")).toBeVisible();
    await expect(box.getByRole("link", { name: `#${id.at(-1)!.slice(0, 8)}` })).toBeVisible();
    await app.locator("h1").hover();
    await expect(box).toHaveCount(0);
  }
  // Not while it moves, nor when it only passes.
  const at = (await row.locator(".excerpt a").boundingBox())!;
  for (let step = 0; step < 10; step++) {
    await page.mouse.move(at.x + 5 + step * 5, at.y + 5);
    await page.waitForTimeout(100);
    await expect(box).toHaveCount(0, { timeout: 1 });
  }
  await app.locator("h1").hover();
  await page.waitForTimeout(800);
  await expect(box).toHaveCount(0);
  // Nor on the title.
  await row.locator("h2 a").hover();
  await page.waitForTimeout(800);
  await expect(box).toHaveCount(0);
  await row.locator(".excerpt a").hover();
  await expect(box).toBeVisible();
  await row.locator(".excerpt a").click();
  await expect(app.locator("article.post").first()).toBeVisible();
  await expect(box).toHaveCount(0);
});

test("a closed thread says so", async ({ app }) => {
  await app.getByRole("link", { name: maps }).first().click();
  await expect(app.getByText("This thread is closed.")).toBeVisible();
});

test("a link to a reply opens its thread at that reply", async ({ page, app }) => {
  const reply = app.locator("article").nth(4).locator(".reply a").last();
  const id = (await reply.getAttribute("href"))!.split("/").pop()!;
  await reply.click();
  const wanted = app.locator("article.wanted");
  await expect(wanted).toHaveAttribute("id", id);
  await expect(wanted).toBeInViewport();
  // The address bar can be copied, and a reload stays here.
  await expect(page).toHaveURL(/#\/p\/[0-9a-f]{64}\/[0-9a-f]{16}$/);
  const link = page.url();
  await page.reload();
  await expect(wanted).toBeInViewport();
  const other = await page.context().newPage();
  await other.goto(link);
  await expect(inside(other).locator("article.wanted")).toBeInViewport();
});

test("going back returns to the same place on the front page", async ({ page, app }) => {
  const far = app.locator("article").nth(25);
  await far.scrollIntoViewIfNeeded();
  await far.locator("h2 a").click();
  await expect(app.locator("article.post").first()).toBeInViewport();
  await page.goBack();
  await expect(app.locator("article")).toHaveCount(40);
  await expect(far).toBeInViewport();
});

test("the pages of the front page show every thread once", async ({ app }) => {
  const seen = new Set<string>();
  for (const [number, count] of [[1, 40], [2, 40], [3, 10]]) {
    if (number > 1) await app.locator(".pages").getByTitle(`page ${number}`).click();
    await expect(app.locator("article")).toHaveCount(count);
    await expect(app.locator('.pages [aria-current="page"]')).toHaveAttribute("title", `page ${number}`);
    await expect(app.locator("h1")).toBeInViewport();
    for (const link of await app.locator("h2 a").all()) seen.add((await link.getAttribute("href"))!);
  }
  expect(seen.size).toBe(90);
  // The front page forgets the place on another of its pages.
  await app.locator("article").last().locator("h2 a").click();
  await logo(app).click();
  await expect(app.locator("article")).toHaveCount(40);
  await expect(app.locator("h1")).toBeInViewport();
});

test("a link to a post that is gone says so, and shows the thread", async ({ page, app }) => {
  const thread = await app.locator("article").nth(1).locator("h2 a").getAttribute("href");
  await page.goto(`${url}${thread}/0123456789abcdef`);
  await expect(app.getByText("Post not found.")).toBeVisible();
  await expect(app.locator("article.post")).toHaveCount(8);
});

test("the same link works again after scrolling away", async ({ app }) => {
  await app.locator("article").nth(4).locator("h2 a").click();
  const link = app.locator("main article.post").nth(3).locator(".text a");
  const wanted = app.locator("article.wanted .author");
  for (let time = 0; time < 2; time++) {
    await link.click();
    await expect(wanted).toBeInViewport();
    await link.scrollIntoViewIfNeeded();
    await expect(wanted).not.toBeInViewport();
  }
});

test("a new address in the address bar is one step in the history", async ({ page, app }) => {
  await app.getByRole("link", { name: novels }).first().click();
  await expect(app.locator("h1")).toHaveText(novels);
  await page.goto(`${url}#/nothing`);
  await expect(app.locator("h1")).toHaveText("There is no such page");
  await page.goBack();
  await expect(app.locator("h1")).toHaveText(novels);
  await page.goBack();
  await expect(app.locator("article")).toHaveCount(40);
});

test("very long posts are folded", async ({ app }) => {
  await app.locator("article").nth(8).locator("h2 a").click();
  const post = app.locator("article.post").nth(1);
  const height = async () => (await post.boundingBox())!.height;
  expect(await height()).toBeLessThan(1200);
  await post.getByRole("button", { name: "Show all 16000 lines" }).click();
  await expect.poll(height).toBeGreaterThan(100_000);
});

test("a refused connection is reported", async ({ page, app }) => {
  // The wrapper allows 32 connections, and only says "error" about the next.
  await page.addInitScript(() => {
    if (window === window.top) return;
    const url = `ws://${location.host}/v1/contract/command?encodingProtocol=native`;
    for (let id = 0; id < 32; id++) {
      window.parent.postMessage({ __freenet_ws__: true, type: "open", id: `x${id}`, url }, "*");
    }
  });
  await page.reload();
  await expect(app.getByRole("status")).toContainText("No connection to Freenet");
});

test("a link to nothing says so", async ({ page, app }) => {
  await expect(app.locator("article").first()).toBeVisible();
  await page.goto(`${url}#/nothing`);
  await expect(app.locator("h1")).toHaveText("There is no such page");
  await page.goto(`${url}#/page/50`);
  await expect(app.getByText("There is no page 50.")).toBeVisible();
  await page.goto(`${url}#/p/${"0".repeat(64)}`);
  await expect(app.locator("h1")).toHaveText("Thread not found", { timeout: 50_000 });
  await expect(app.locator(".note")).toContainText("Perhaps nobody keeps this thread any more.");
});

test("text from posts never runs", async ({ page, app }) => {
  await app.locator("article").nth(6).locator("h2 a").click();
  const text = app.locator("article.post").first().locator(".text");
  await expect(text).toContainText("<script>document.title='broken in'</script><img src=x");
  await expect(app.locator(".text script, .text img")).toHaveCount(0);
  await expect(text.locator("a")).toHaveCount(0);
  await logo(app).click();
  await expect(app.locator("h2 b")).toHaveCount(0);
  await expect(app.locator("h2").nth(5)).toHaveText('<b>Not bold</b> & "quoted"');
  await expect(page).toHaveTitle(boardName);
});

test("the tab of the browser shows the name of the board and our logo", async ({ page, app }) => {
  await expect(app.locator("h1")).toHaveText(boardName);
  await expect(page).toHaveTitle(boardName);
  // The tab belongs to the wrapper, and not to our page inside it.
  const icon = page.locator('link[rel="icon"]');
  await expect(icon).toHaveAttribute("href", `data:image/png;base64,${readFileSync("../../logo.png", "base64")}`);
});

test("a banned member's reply is hidden in a thread that the ban did not reach", async ({ app }) => {
  await app.locator(`h2 a[href="${links[5]}"]`).click();
  await expect(app.locator("main article.post")).toHaveCount(11);
  await expect(app.getByText("From a banned member.")).toHaveCount(0);
});

test("a web address opens in a new tab that cannot reach back", async ({ app }) => {
  await app.locator("article").nth(5).locator("h2 a").click();
  const link = app.locator("article.post").first().locator(".text a");
  await expect(link).toHaveAttribute("href", "https://example.org/a?b=1&c=2");
  await expect(link).toHaveAttribute("target", "_blank");
  await expect(link).toHaveAttribute("rel", "noopener noreferrer");
});

test("every page ends with the motto and a link to the source", async ({ page, app }) => {
  // Nothing leaves this computer.
  const source = "https://github.com/ofansifkapital/freechan";
  await page.context().route(`${source}**`, (route) => route.fulfill({ body: "the source" }));
  for (const place of ["", "#/nothing", await app.locator("h2 a").first().getAttribute("href")]) {
    await page.goto(url + place);
    await expect(app.locator("footer p").last()).toHaveText(motto);
    const tab = page.waitForEvent("popup");
    await app.locator("footer").getByRole("link", { name: "freechan" }).click();
    await expect(await tab).toHaveURL(source);
  }
});

test("the logo at the bottom does what the one at the top does, and ends at the top of the front page", async ({ page, app }) => {
  const below = app.locator("footer").getByRole("link", { name: "front page" });
  const down = () => app.locator("body").evaluate(() => scrollY);
  await app.locator("h2 a").first().click();
  await expect(app.locator("article.post").first()).toBeVisible();
  await below.click();
  await expect(app.locator("h1")).toHaveText(boardName);
  await below.scrollIntoViewIfNeeded();
  expect(await down()).toBeGreaterThan(500);
  await below.click();
  await expect.poll(down).toBe(0);
});

test("a link to a post shows the start of the post under the mouse", async ({ app }) => {
  await app.locator("article").nth(4).locator("h2 a").click();
  const posts = app.locator("main article.post");
  await expect(posts).toHaveCount(4);
  const box = app.locator("div.hover");

  // A long post is cut off.
  await posts.nth(3).locator(".text a").hover();
  await expect(box).toContainText("A long post.");
  await expect(box).toBeInViewport({ ratio: 1 });
  expect((await box.boundingBox())!.height).toBeLessThanOrEqual(800 * 0.45 + 1);

  // A post in another thread comes with its image, and this page stays.
  const [other, gone] = await posts.nth(1).locator(".text a").all();
  await other.hover();
  await expect(box.locator(".author")).toBeVisible();
  await expect(box.locator("img")).toBeVisible();
  await expect(posts).toHaveCount(4);
  await gone.hover();
  await expect(box).toHaveText("Post not found.");

  // A click still leads there, and closes the box.
  await other.click();
  await expect(app.locator("article.wanted")).toBeInViewport();
  await expect(box).toHaveCount(0);
});

test("the box does not reveal a hidden post", async ({ app }) => {
  await app.getByRole("link", { name: novels }).first().click();
  await app.locator("article.post").nth(2).locator(".text a").hover();
  const box = app.locator("div.hover");
  await expect(box).toContainText("Hidden by the admin: a test");
  await expect(box.locator(".text")).toHaveCount(0);
});

test("a tag leads to the page of its threads", async ({ app }) => {
  await expect(app.locator("article")).toHaveCount(40);
  await app.locator("main > nav").last().getByRole("link", { name: "craft" }).click();
  await expect(app.locator("h1")).toHaveText("/ craft /");
  await expect(app.locator("article").first()).toBeVisible();
  for (const tags of await app.locator("article .tags").allTextContents()) expect(tags).toContain("/ craft /");
  // A thread of that page has the same number of posts as on the front page.
  const second = app.locator("article", { hasText: novels }).first();
  await expect(second.locator(".meta").first()).toContainText("with 7 posts");
  await app.locator("main > nav").last().getByRole("link", { name: "empty" }).click();
  await expect(app.locator("h1")).toHaveText("/ empty /");
  await expect(app.getByText("No threads yet.")).toBeVisible({ timeout: 50_000 });
});

const name = /^[a-z]+\.[0-9a-f]{6}$/;

test("every post has the name of its author", async ({ app }) => {
  await app.getByRole("link", { name: "Reading thread: long novels" }).first().click();
  const authors = app.locator("article.post .by");
  await expect(authors).toHaveCount(8);
  const names = await authors.allTextContents();
  for (const each of names) expect(each).toMatch(name);
  expect(new Set(names).size).toBe(8);
  await expect(authors.first()).toHaveAttribute("title", /, has this key since \d{4}-\d\d-\d\d$/);
});

test("a chosen name never hides the name that comes from the key", async ({ app }) => {
  await app.locator("h2 a").first().click();
  await expect(app.locator("article.post .by").first()).toHaveText(/^first_member \([a-z]+\.[0-9a-f]{6}\)$/);
});
