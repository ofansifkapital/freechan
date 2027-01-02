import type { Page } from "@playwright/test";
import { boardName, boxOnly, expect, inside, links, test, url } from "./board";

const name = /^[a-z]+\.[0-9a-f]{6}$/;

test("a click on a name opens the page of the member, with their threads and replies", async ({ page, app }) => {
  // By the first member, who has a nickname.
  await app.locator(`h2 a[href="${links[10]}"]`).click();
  const author = app.locator("article.post").first().locator(".by");
  await expect(author).toHaveText(/^first_member \([a-z]+\.[0-9a-f]{6}\)$/);
  const who = (await author.textContent())!;
  const thread = (await app.locator("h1").textContent())!;
  await author.click();
  await expect(app.locator("h1")).toHaveText(who);
  // Every tenth thread is theirs. Their number of posts comes from the thread.
  await expect(app.locator("article h2")).toHaveCount(9);
  const row = app.locator("article", { has: app.locator(`h2 a[href="${links[10]}"]`) });
  await expect(row.locator("h2")).toHaveText(thread);
  await expect(row.locator(".meta")).toContainText("with 21 posts");
  await expect(app.getByText("Loading older posts ...")).toHaveCount(0);

  const posts = app.getByRole("navigation", { name: "Posts of this member" });
  await expect(posts).toHaveText("threads / replies");
  await posts.getByRole("link", { name: "replies" }).click();
  const answers = app.locator("article");
  await expect(answers.locator("h2").first()).toHaveText(/^in thread ".+":$/);
  await expect(answers.locator(".reply")).toHaveCount(40);
  // A reply leads to its place in the thread, and from there it is one step back.
  const reply = answers.nth(1).locator(".reply").first();
  const text = (await reply.locator("a").first().textContent())!;
  await reply.locator("a").first().click();
  await expect(app.locator("article.wanted .by")).toHaveText(who);
  await expect(app.locator("article.wanted .text")).toContainText(text.slice(0, 20));
  await page.goBack();
  await expect(answers.locator(".reply")).toHaveCount(40);
  await app.getByRole("navigation", { name: "Pages" }).getByTitle("page 2").click();
  await expect(app.locator("h1")).toHaveText(who);
  await expect(answers.first()).toBeVisible();
  await posts.getByRole("link", { name: "threads" }).click();
  await expect(app.locator("article h2")).toHaveCount(9);
});

test("the page shows what the front page has forgotten, also when the thread is gone", async ({ app }) => {
  await app.locator(`h2 a[href="${links[1]}"]`).click();
  const author = app.locator("article.post").first().locator(".by");
  await expect(author).toHaveText(name);
  await author.click();
  const old = app.locator("article").last();
  await expect(old.locator("h2")).toHaveText("A forgotten thread");
  await expect(old.locator(".meta")).not.toContainText("posts");
  await app.getByRole("link", { name: "replies" }).click();
  const pages = app.getByRole("navigation", { name: "Pages" });
  await pages.getByRole("link").last().click();
  const gone = app.locator("article", { hasText: "A forgotten reply." });
  await expect(gone.locator("h2")).toHaveText("in a thread that was not found:");
  // Its box had this one too, and the front page knows that it is hidden.
  await expect(app.getByText("A hidden reply.")).toHaveCount(0);
});

test("a member whom nobody knows has no page", async ({ page, app }) => {
  await expect(app.locator("h2").first()).toBeVisible();
  await page.goto("about:blank");
  await page.goto(`${url}#/u/${"ab".repeat(32)}`);
  await expect(inside(page).getByText("Perhaps nobody keeps the posts of this member")).toBeVisible();
});

/** How much the page sends to the node from now on. */
function sent(page: Page) {
  const all = { bytes: 0 };
  page.on("websocket", (socket) => socket.on("framesent", (frame) => (all.bytes += frame.payload.length)));
  return all;
}

test("the first visitor fills the box of a member, and the next one sends nothing", async ({ page, app }) => {
  await app.locator(`h2 a[href="${links[6]}"]`).click();
  await app.locator("article.post").first().locator(".by").click();
  await expect(app.locator("article h2")).toHaveCount(9);
  const link = `#${page.url().split("#")[1]}`;
  const visit = async (place: string) => {
    const next = await page.context().newPage();
    const count = sent(next);
    await next.goto(url + place);
    await expect(inside(next).locator("article h2").first()).toBeVisible();
    await expect(inside(next).getByText("Loading older posts ...")).toHaveCount(0);
    await next.waitForTimeout(2000);
    await next.close();
    return count.bytes;
  };
  // Every page sends what keeps the front page and the tag pages.
  const usual = await visit("");
  // Filling takes the contract along, or at least a hundred notes.
  await expect(async () => expect(await visit(link)).toBeLessThan(usual + 40_000)).toPass({ timeout: 30_000 });
  expect(await boxOnly(page, link)).toContain("posted");
});

test("the tab has the title of the thread, for bookmarks", async ({ page, app }) => {
  await expect(page).toHaveTitle(boardName);
  await app.locator(`h2 a[href="${links[1]}"]`).click();
  await expect(page).toHaveTitle(`${boardName} - Reading thread: long novels`);
  await app.locator("article.post").first().locator(".by").click();
  await expect(page).toHaveTitle(boardName);
});
