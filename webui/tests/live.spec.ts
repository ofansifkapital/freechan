import type { FrameLocator, Page } from "@playwright/test";
import { button, expect, field, inside, login, test, url } from "./board";

const post = (app: FrameLocator, text: string) => app.locator("article.post").filter({ hasText: text });

/** A member at the other node, on the same page. */
async function elsewhere(page: Page) {
  const other = await page.context().newPage();
  await other.goto(page.url().replace(":7572/", ":7571/"));
  await login(inside(other));
  return inside(other);
}

/** Opens a thread that no other test writes to. One that the member voted against has no link in its title. */
async function open(app: FrameLocator, number: number) {
  await app.locator("article h2 a").nth(number).click();
  await expect(app.locator("article.post").first()).toBeVisible();
}

async function answer(member: FrameLocator, text: string) {
  await field(member, "Text").fill(text);
  await button(member, "Send").click();
  await expect(member.locator("article.wanted")).toContainText(text);
}

test("a new reply appears by itself, and leaves alone what the reader is writing", async ({ page, app }) => {
  await login(app);
  await open(app, 25);
  const text = field(app, "Text");
  await text.pressSequentially("Half a sen");
  await answer(await elsewhere(page), "It came by itself");
  await expect(post(app, "It came by itself")).toBeVisible();
  await page.bringToFront();
  await expect(text).toBeFocused();
  await page.keyboard.type("tence");
  await expect(text).toHaveValue("Half a sentence");
});

test("a new thread appears on the front page by itself", async ({ page, app }) => {
  await expect(app.locator("article").first()).toBeVisible();
  const member = await elsewhere(page);
  await member.getByRole("link", { name: "+ new thread" }).click();
  await field(member, "Title").fill("A thread by itself");
  await field(member, "books").check();
  await field(member, "Text").fill("The first post.");
  await button(member, "Send").click();
  await expect(member.locator("article.wanted")).toBeVisible();
  await expect(app.getByRole("link", { name: "A thread by itself" })).toBeVisible();
});

test("the box with a post goes when a newer reply takes its place on the front page", async ({ page, app }) => {
  const row = app.locator("article").nth(17);
  const old = row.locator(".reply > span > a").first();
  const link = (await old.getAttribute("href"))!;
  const member = await elsewhere(page);
  await member.locator(`a[href="${link}"]`).click();
  await expect(member.locator("article.wanted")).toBeVisible();
  await page.bringToFront();
  await old.hover();
  const box = app.locator("div.hover").getByRole("link", { name: `#${link.split("/").pop()!.slice(0, 8)}` });
  await expect(box).toBeVisible();
  for (const text of ["Newer", "Newest"]) await answer(member, `${text} on the front page`);
  await expect(app.locator(".reply", { hasText: "Newest on the front page" })).toBeVisible();
  await expect(app.locator(`.reply a[href="${link}"]`)).toHaveCount(0);
  await expect(box).toHaveCount(0, { timeout: 5000 });
});

test("a button stops new posts, and brings them all when it starts them again", async ({ page, app }) => {
  await open(app, 29);
  await button(app, "Live:on").click();
  const member = await elsewhere(page);
  await answer(member, "Not yet");
  await page.waitForTimeout(3000);
  await expect(post(app, "Not yet")).toHaveCount(0);
  await button(app, "Live:off").click();
  await expect(post(app, "Not yet")).toBeVisible();
  await answer(member, "Now again");
  await expect(post(app, "Now again")).toBeVisible();
});

test("a page that the reader has left is not sent any more", async ({ page }) => {
  let received = 0;
  page.on("websocket", (socket) => socket.on("framereceived", (frame) => (received += frame.payload.length)));
  await page.goto(url);
  const app = inside(page);
  await open(app, 33);
  const member = await elsewhere(page);
  const before = received;
  await answer(member, "While the reader is here");
  await expect(post(app, "While the reader is here")).toBeVisible();
  expect(received).toBeGreaterThan(before);
  await app.getByRole("link", { name: "front page" }).click();
  // At once, so Freenet may go on sending the front page until it changes once more.
  await open(app, 37);
  await answer(member, "While the reader is elsewhere");
  await page.waitForTimeout(3000);
  const after = received;
  await answer(member, "And still elsewhere");
  await page.waitForTimeout(3000);
  expect(received).toBe(after);
});

/** If Freenet takes the end of a subscription after the start of the next one, the page hears nothing more. */
test("a page ends no subscription that it never began", async ({ page }) => {
  const [begun, ended] = [new Set<string>(), [] as string[]];
  const all: string[] = [];
  page.on("websocket", (socket) =>
    socket.on("framesent", (frame) => {
      const sent = Buffer.from(frame.payload as Buffer);
      const [kind, box] = [sent.toString("hex", 0, 8), sent.toString("hex", 8, 40)];
      if (kind === "0100000002000000") {
        all.push(box);
        if (sent[41]) begun.add(box);
      }
      if (kind === "0100000004000000") ended.push(box);
    }),
  );
  await page.goto(url);
  const app = inside(page);
  await open(app, 35);
  await app.getByRole("link", { name: "front page" }).click();
  await expect(app.locator("article h2").first()).toBeVisible();
  await page.waitForTimeout(1500);
  expect(all.length).toBeGreaterThan(40);
  // The front page and the thread, each when the reader left it.
  expect(new Set(ended).size).toBe(2);
  expect(ended.filter((box) => !begun.has(box))).toEqual([]);
});
