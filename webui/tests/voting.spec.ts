import type { FrameLocator, Locator, Page } from "@playwright/test";
import { back, button, expect, inside, links, login, test, url } from "./board";

const good = (post: Locator) => post.getByRole("button", { name: "good post" }).first();
const junk = (post: Locator) => post.getByRole("button", { name: "junk" }).first();
const posts = (app: FrameLocator) => app.locator("article.post");

/** By their links: other tests move the front page. */
const entry = (app: FrameLocator, number: number) =>
  app.locator("article").filter({ has: app.locator(`h2 a[href="${links[number]}"]`) });

async function open(app: FrameLocator, number: number) {
  await entry(app, number).locator("h2 a").click();
  await expect(posts(app).first()).toBeVisible();
}

/** The same page at the other node, without a login. */
async function elsewhere(page: Page) {
  const other = await page.context().newPage();
  await other.goto(page.url().replace(":7572/", ":7571/"));
  return inside(other);
}

const pressed = (button: Locator, yes: boolean) => expect(button).toHaveAttribute("aria-pressed", String(yes));

test("a thread shows how much its votes weigh, and folds what most call junk", async ({ app }) => {
  await open(app, 7);
  const [first, second, third] = [1, 2, 3].map((n) => posts(app).nth(n));
  // Three votes, and one of them weighs 2.
  await expect(good(first)).toHaveText("4");
  await expect(junk(first)).toHaveText("");
  await expect(good(third)).toHaveText("");
  await expect(junk(second)).toHaveText("5");
  await expect(second.locator(".text")).toHaveCount(0);
  await expect(second.locator(".by")).toHaveCount(0);
  await button(app, "(view hidden)").click();
  await expect(second.locator(".text")).toBeVisible();
  await expect(second.locator(".by")).toBeVisible();
  await button(app, "(collapse hidden)").click();
  await expect(second.locator(".text")).toHaveCount(0);
});

test("the front page shows the best reply and the newest", async ({ app }) => {
  const thread = entry(app, 7);
  const replies = thread.locator(".reply");
  await expect(good(replies.first())).toHaveText("4");
  await expect(replies).toHaveCount(2);
  const [best, newest] = await replies.locator("a").evaluateAll((all) => all.map((a) => a.getAttribute("href")));
  await thread.locator("h2 a").click();
  const ids = posts(app).locator(".meta a", { hasText: "#" });
  await expect(ids.first()).toBeVisible();
  expect(await ids.nth(1).getAttribute("href")).toBe(best);
  expect(await ids.last().getAttribute("href")).toBe(newest);
});

test("a vote arrives, can change, and can be taken back", async ({ page, app }) => {
  await login(app);
  await open(app, 11);
  const post = posts(app).first();
  const other = posts(await elsewhere(page)).first();
  await expect(good(other)).toBeVisible();
  await good(post).click();
  await pressed(good(post), true);
  await expect(post.getByText("received")).toBeVisible();
  await expect(good(post)).toHaveText("1");
  await expect(good(other)).toHaveText("1");
  await pressed(good(other), false);

  // A cross folds the post at once, for this member alone.
  await junk(post).click();
  await expect(post.locator(".text")).toHaveCount(0);
  await expect(junk(post)).toHaveText("1");
  await expect(good(post)).toHaveText("");
  await expect(junk(other)).toHaveText("1");
  await expect(other.locator(".text")).toBeVisible();

  await junk(post).click();
  await expect(post.locator(".text")).toBeVisible();
  await expect(junk(other)).toHaveText("");
  await expect(junk(post)).toHaveText("");
  await expect(good(post)).toHaveText("");
});

test("a vote is still there after a reload, and quick clicks all count", async ({ page, app }) => {
  await login(app);
  // Its first post is by the third member, and replies 0 to 5 are by others than the first.
  await open(app, 12);
  for (const n of [0, 1, 2, 3]) await good(posts(app).nth(n)).click();
  await junk(posts(app).nth(3)).click();
  for (const n of [0, 1, 2]) await expect(good(posts(app).nth(n))).toHaveText("1");
  await expect(junk(posts(app).nth(3))).toHaveText("1");
  await page.reload();
  await expect(good(posts(app).first())).toHaveText("1");
  for (const n of [0, 1, 2]) await pressed(good(posts(app).nth(n)), true);
  await expect(posts(app).nth(3).locator(".text")).toHaveCount(0);
});

test("nobody can vote on their own post", async ({ app }) => {
  await login(app);
  // By the first member.
  await expect(good(entry(app, 20))).toBeDisabled();
  await open(app, 20);
  await expect(good(posts(app).first())).toBeDisabled();
  await expect(junk(posts(app).first())).toBeDisabled();
  await expect(good(posts(app).nth(1))).toBeEnabled();
});

test("a vote on the front page counts, and a cross folds the thread there", async ({ page, app }) => {
  await login(app);
  const title = (await entry(app, 16).locator("h2").textContent())!;
  // Folded, it has no link.
  const place = await entry(app, 16).evaluate((e) => [...e.parentElement!.querySelectorAll("article")].indexOf(e as HTMLElement));
  const thread = app.locator("article").nth(place);
  await junk(thread).click();
  await expect(thread.locator("h2")).toHaveCount(0);
  await expect(thread.getByText(title.slice(0, 20))).toBeVisible();
  await expect(thread.getByText("received")).toBeVisible();
  await thread.getByRole("button", { name: "(view hidden)" }).click();
  await thread.locator("h2 a").click();
  await expect(junk(posts(app).first())).toHaveText("1");
  await pressed(junk(posts(app).first()), true);
  const other = posts(await elsewhere(page)).first();
  await expect(junk(other)).toHaveText("1");
});

test("a vote that does not arrive is undone, with the reason", async ({ page, app }) => {
  await login(app);
  await open(app, 19);
  const post = posts(app).first();
  await expect(good(post)).toBeEnabled();
  await page.routeWebSocket(/contract.command/, (socket) => socket.close());
  await good(post).click();
  await expect(post.getByRole("alert")).toBeVisible();
  await pressed(good(post), false);
});

test("two clicks that both fail are both undone", async ({ page, app }) => {
  await login(app);
  await open(app, 19);
  const post = posts(app).first();
  await expect(good(post)).toBeEnabled();
  // The second click comes while the first is on its way.
  await page.routeWebSocket(/contract.command/, async (socket) => {
    await new Promise((done) => setTimeout(done, 1500));
    socket.close();
  });
  await good(post).click();
  await pressed(good(post), true);
  await junk(post).click();
  await pressed(junk(post), true);
  await expect(post.getByRole("alert")).toBeVisible();
  await pressed(junk(post), false);
  await pressed(good(post), false);
});

test("a tab shows a vote that the member changed in another tab", async ({ page, app }) => {
  await login(app);
  await page.goto(`${url}${links[23]}`);
  const post = posts(app).nth(1);
  await good(post).click();
  await expect(post.getByText("received")).toBeVisible();
  const tab = await page.context().newPage();
  await tab.goto(page.url());
  const other = posts(inside(tab)).nth(1);
  await pressed(good(other), true);
  await junk(other).click();
  await expect(other.getByText("received")).toBeVisible();
  await page.bringToFront();
  await back(page);
  await pressed(junk(post), true);
  await pressed(good(post), false);
});

test("a vote from the front page stays, but does not hide what another tab changed", async ({ page, app }) => {
  await login(app);
  const [one, two] = [entry(app, 24), entry(app, 26)];
  for (const thread of [one, two]) {
    await good(thread).click();
    await expect(thread.getByText("received").first()).toBeVisible();
  }
  await one.locator("h2 a").click();
  await pressed(good(posts(app).first()), true);
  await app.getByRole("link", { name: "front page" }).click();
  await pressed(good(one), true);
  const tab = await page.context().newPage();
  await tab.goto(`${url}${links[26]}`);
  const other = posts(inside(tab)).first();
  await pressed(good(other), true);
  await junk(other).click();
  await expect(other.getByText("received")).toBeVisible();
  await page.bringToFront();
  await back(page);
  await pressed(good(two), true);
  await two.locator("h2 a").click();
  await pressed(junk(app.locator("article").first()), true);
});
