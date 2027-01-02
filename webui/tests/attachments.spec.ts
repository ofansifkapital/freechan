import type { FrameLocator, Page } from "@playwright/test";
import { button, expect, test, url } from "./board";

const article = (app: FrameLocator, number: number) => app.locator("article").nth(number);
const post = (app: FrameLocator) => app.locator("article.post").first();
const loads = (page: Page, name: string) => {
  const seen: string[] = [];
  page.on("request", (request) => {
    if (request.url().endsWith(name)) seen.push(request.url());
  });
  return seen;
};

test("a file loads only when someone looks at it", async ({ page, app }) => {
  const seen = loads(page, "/image.avif");
  await page.reload();
  const image = article(app, 0).locator("img");
  await expect(image).toBeVisible();
  // The moving picture stays still as well.
  await article(app, 12).scrollIntoViewIfNeeded();
  await expect(article(app, 12).locator("img")).toBeVisible();
  await page.waitForTimeout(1000);
  expect(seen).toEqual([]);

  const box = app.locator("img.hover");
  for (const place of ["front", "thread"]) {
    await image.hover();
    await expect(box).toBeInViewport({ ratio: 1 });
    await expect(box).not.toHaveClass(/loading/);
    expect((await box.boundingBox())!.width).toBeGreaterThan((await image.boundingBox())!.width);
    await app.locator("h1").hover();
    await expect(box).toHaveCount(0);
    await image.hover();
    await expect(box).toHaveCount(1);
    await image.click();
    await expect(box).toHaveCount(0);
    if (place === "front") await expect(post(app)).toBeVisible();
  }
  // Once: the second time it is there already.
  expect(seen.length).toBe(1);

  // The second click was in the thread, so the image is large now.
  await expect(post(app).locator(".large img")).toBeVisible();
  await expect(button(app, "contract")).toHaveCount(0);
  await post(app).locator(".large img").click();
  await expect(post(app).locator("img.thumb")).toBeVisible();
  await expect(post(app).locator(".large")).toHaveCount(0);
});

test("a video plays under the mouse, and has controls after a click", async ({ page, app }) => {
  const seen = loads(page, "/clip.webm");
  await article(app, 9).scrollIntoViewIfNeeded();
  await article(app, 9).locator("img").hover();
  const video = app.locator("video.hover");
  const time = () => video.evaluate((v: HTMLVideoElement) => v.currentTime);
  await expect(video).toBeInViewport({ ratio: 1 });
  await expect.poll(time).toBeGreaterThan(0.3);
  await article(app, 9).locator("img").click();
  await expect(video).toHaveCount(0);

  await post(app).locator("img").click();
  const large = post(app).locator("video");
  await expect(large).toHaveAttribute("controls");
  // After a click, browsers allow the sound.
  await expect.poll(() => large.evaluate((v: HTMLVideoElement) => v.currentTime)).toBeGreaterThan(0.3);
  expect(await large.evaluate((v: HTMLVideoElement) => v.muted)).toBe(false);
  await large.click();
  await expect.poll(() => large.evaluate((v: HTMLVideoElement) => v.paused)).toBe(true);
  await button(app, "contract").click();
  await expect(post(app).locator("img.thumb")).toBeVisible();
  expect(seen.length).toBe(1);
});

test("what has no honest preview is only a link", async ({ page, app }) => {
  const seen = loads(page, ".webm");
  await page.reload();
  // 15 has no preview, and the preview of 21 is not the one that was promised.
  for (const [number, name] of [[15, "forbidden.webm"], [21, "image.avif"]] as const) {
    await article(app, number).scrollIntoViewIfNeeded();
    const link = article(app, number).locator("a.file");
    await expect(link).toHaveText(new RegExp(`^freenet:\\w{7}\u2026/${name}$`));
    await expect(link).toHaveAttribute("target", "_blank");
    await expect(link).toHaveAttribute("title", new RegExp(`^freenet:\\w{43,44}/${name}$`));
    await expect(article(app, number).locator("img")).toHaveCount(0);
  }
  expect(seen).toEqual([]);
  const opened = page.waitForEvent("popup");
  await article(app, 15).locator("a.file").click();
  await expect(await opened).toHaveURL(/^http:\/\/127.0.0.1:7572\/v1\/contract\/web\/\w+\/forbidden.webm$/);
});

test("a file that is not what the post says is never shown", async ({ app }) => {
  // The file of 3 has another hash, and 18 is a video of a kind that we do not show.
  for (const number of [3, 18]) {
    await article(app, number).scrollIntoViewIfNeeded();
    const image = article(app, number).locator("img");
    await image.hover();
    await expect(article(app, number).locator("a.file")).toBeVisible();
    await expect(image).toHaveCount(0);
    await expect(app.locator(".hover")).toHaveCount(0);
  }
});

test("a false post does no harm to the picture that it names", async ({ app }) => {
  const [honest, liar] = [article(app, 6), article(app, 24)];
  await liar.scrollIntoViewIfNeeded();
  await liar.locator("img").hover();
  await expect(liar.locator("a.file")).toBeVisible();
  await honest.scrollIntoViewIfNeeded();
  await honest.locator("img").hover();
  await expect(app.locator("img.hover")).not.toHaveClass(/loading/);
  await expect(honest.locator("a.file")).toHaveCount(0);
});

test("a preview that is too large is not loaded to the end", async ({ page, app }) => {
  const done: number[] = [];
  page.on("requestfinished", async (request) => {
    if (request.url().endsWith("/preview.webp")) done.push((await request.sizes()).responseBodySize);
  });
  await page.reload();
  await article(app, 27).scrollIntoViewIfNeeded();
  await expect(article(app, 27).locator("a.file")).toBeVisible();
  await page.waitForTimeout(1000);
  expect(done.length).toBeGreaterThan(0);
  expect(Math.max(...done)).toBeLessThan(1 << 20);
});

test("a picture opens with the keyboard", async ({ app }) => {
  await article(app, 0).locator("h2 a").click();
  await post(app).getByRole("button", { name: "Preview of image.avif" }).press("Enter");
  await expect(post(app).locator(".large img")).toBeVisible();
});

test("a direct link to a file shows the file alone", async ({ page, app }) => {
  await article(app, 0).locator("h2 a").click();
  const link = post(app).locator(".meta a", { hasText: "freenet:" });
  const address = (await link.getAttribute("href"))!;
  const answer = await page.goto(new URL(address, url).href);
  expect(answer!.headers()["content-type"]).toBe("image/avif");
});
