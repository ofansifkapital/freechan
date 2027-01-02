import type { FrameLocator } from "@playwright/test";
import { button, expect, field, inside, kept, links, login, logout, start, test, url } from "./board";

// They count what the node keeps, so one after the other.
test.describe.configure({ mode: "default" });

const pictures = "../../tools/pictures";
const settled = (count: number) => expect.poll(() => kept().length, { timeout: 30_000 }).toBe(count);

async function send(app: FrameLocator, picture: string) {
  await field(app, "File").setInputFiles(`${pictures}/${picture}`);
  await expect(app.locator(".compose").getByAltText("Preview")).toBeVisible();
  await button(app, "Send").click();
  await expect(app.locator("article.wanted")).toBeVisible();
}

test("every reader keeps the pages of the board, and no thread", async ({ app }) => {
  await logout(app);
  const tags = app.locator("main > nav").last().getByRole("link");
  await expect(tags.first()).toBeVisible();
  // With the webUI, the front page and the reputation box. One tag has no thread, so it has no page yet.
  await settled(3 + (await tags.count()) - 1);
  await app.locator(`h2 a[href="${links[1]}"]`).click();
  await expect(button(app, "Keep")).toBeVisible();
  await expect(button(app, "Keep")).toHaveAttribute("title", /can weaken your mask/);
});

test("a click keeps a thread with its files, new ones follow, and another click lets go", async ({ page, app }) => {
  await login(app);
  const before = kept().length;
  await start(app, "Worth keeping");
  await send(app, "moving.avif");
  // Not even one's own thread, without a click.
  await expect(button(app, "Keep")).toBeVisible();
  expect(kept().length).toBe(before);
  await button(app, "Keep").click();
  await expect(button(app, "Kept")).toBeVisible();
  await settled(before + 3);

  const other = await page.context().newPage();
  await other.goto(page.url().replace(":7572/", ":7571/"));
  const member = inside(other);
  await login(member);
  await expect(button(member, "Keep")).toBeVisible();
  await field(member, "Text").fill("Another picture");
  await send(member, "2.avif");
  await expect(app.locator("article.post")).toHaveCount(2);
  // Later tests need nobody to be logged in at that node.
  await logout(member);
  await other.close();
  await settled(before + 5);

  // It works without a login, and in every tab.
  await logout(app);
  await page.reload();
  await expect(button(app, "Kept")).toHaveAttribute("aria-pressed", "true");
  await button(app, "Kept").click();
  await expect(button(app, "Keep")).toBeEnabled();
  await settled(before);
  await page.reload();
  await expect(button(app, "Keep")).toBeVisible();
});

test("a click keeps the posts of a member, without their threads, and another click lets go", async ({ page, app }) => {
  const before = kept().length;
  await app.locator(`h2 a[href="${links[6]}"]`).click();
  await app.locator("article.post").first().locator(".by").click();
  // Looking at the page does not keep it.
  await expect(button(app, "Keep")).toBeVisible();
  await expect(button(app, "Keep")).toHaveAttribute("title", /keeps this page, .* not the whole posts or their files\. Other nodes/);
  expect(kept().length).toBe(before);
  await button(app, "Keep").click();
  await expect(button(app, "Kept")).toBeVisible();
  await settled(before + 1);
  await app.getByRole("link", { name: "replies" }).click();
  await expect(button(app, "Kept")).toBeVisible();
  await page.reload();
  await expect(button(app, "Kept")).toHaveAttribute("aria-pressed", "true");
  await button(app, "Kept").click();
  await expect(button(app, "Keep")).toBeEnabled();
  await settled(before);
  await page.reload();
  await expect(button(app, "Keep")).toBeVisible();
});

test("it does not keep files that are not what their posts say", async ({ page }) => {
  const before = kept().length;
  // Its picture is another one, but the preview is good. The next has only a link to a forbidden video. The
  // last has a good picture with a preview that is too large.
  for (const [thread, boxes] of [[3, 2], [15, 1], [27, 2]]) {
    await page.goto("about:blank");
    await page.goto(url + links[thread]);
    const app = inside(page);
    await button(app, "Keep").click();
    await expect(button(app, "Kept")).toBeVisible();
    await settled(before + boxes);
    // Until all of them were looked at.
    await expect(app.locator(".keep [role=status]")).toHaveCount(0);
    await page.waitForTimeout(500);
    expect(kept().length).toBe(before + boxes);
    await button(app, "Kept").click();
    await settled(before);
  }
});
