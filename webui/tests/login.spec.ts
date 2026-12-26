import type { FrameLocator } from "@playwright/test";
import { readFileSync } from "node:fs";
import { expect, folder, test } from "./board";

const file = `${folder}/member.key`;
const key = readFileSync(file, "utf8");
const secret = /Seed: (.*)/.exec(key)![1];
const name = /^[a-z]+-[0-9a-f]{6}$/;

const button = (app: FrameLocator, name: string) => app.getByRole("button", { name, exact: true });
const box = (app: FrameLocator) => app.getByRole("textbox", { name: "SkeletonKey" });

async function login(app: FrameLocator, text = key) {
  await button(app, "Import ID").click();
  await box(app).fill(text);
  await button(app, "Import").click();
}

test("every post has the name of its author", async ({ app }) => {
  await app.getByRole("link", { name: "Reading thread: long novels" }).first().click();
  const authors = app.locator("article.post .author");
  await expect(authors).toHaveCount(8);
  const names = await authors.allTextContents();
  for (const each of names) expect(each).toMatch(name);
  expect(new Set(names).size).toBe(8);
});

test("a member logs in, saves the same key again, and logs out", async ({ page, app }) => {
  const sent: string[] = [];
  page.on("request", (request) => sent.push(request.url() + (request.postData() ?? "")));
  page.on("websocket", (socket) =>
    socket.on("framesent", ({ payload }) => sent.push(Buffer.from(payload).toString("latin1"))),
  );
  await page.reload();
  await login(app);
  await expect(app.locator(".login .author")).toHaveText(name);
  await expect(app.getByRole("dialog")).toHaveCount(0);
  await expect(button(app, "Import ID")).toHaveCount(0);

  // The member stays logged in on other pages, under the same name.
  const mine = await app.locator(".login .author").textContent();
  const title = "What did you repair this winter?";
  await app.getByRole("link", { name: title }).first().click();
  await expect(app.locator("h1")).toHaveText(title);
  await expect(app.locator("article.post .author").first()).toHaveText(mine!);

  await button(app, "Export ID").click();
  await expect(box(app)).toHaveValue(key);
  const saving = page.waitForEvent("download");
  await app.getByRole("link", { name: "Save as a file" }).click();
  const saved = await saving;
  expect(readFileSync(await saved.path(), "utf8")).toBe(key);
  // Browsers remember the address of a download.
  expect(saved.url()).toMatch(/^blob:/);
  await button(app, "Copy").click();
  await expect(button(app, "Copied")).toBeVisible();
  await button(app, "Close").click();
  await expect(app.getByRole("dialog")).toHaveCount(0);

  await button(app, "Log out").click();
  await expect(button(app, "Import ID")).toBeVisible();
  await expect(app.locator(".login .author")).toHaveCount(0);

  const bytes = Buffer.from(secret, "base64").toString("latin1");
  expect(sent.length).toBeGreaterThan(0);
  expect(sent.filter((each) => each.includes(secret) || each.includes(bytes))).toEqual([]);
  for (const frame of page.frames()) expect(await frame.content()).not.toContain(secret);
});

test("the copy button copies the whole key", async ({ page, app }) => {
  await login(app);
  await button(app, "Export ID").click();
  await button(app, "Copy").click();
  await button(app, "Close").click();
  await button(app, "Log out").click();
  await button(app, "Import ID").click();
  await box(app).press("Control+V");
  await expect(box(app)).toHaveValue(key);
  await page.keyboard.press("Escape");
  await expect(app.getByRole("dialog")).toHaveCount(0);
  // It is gone from the box too.
  await button(app, "Import ID").click();
  await expect(box(app)).toHaveValue("");
});

test("a key can come from a file", async ({ app }) => {
  await button(app, "Import ID").click();
  await button(app, "Import").click();
  await expect(app.getByRole("alert")).toBeVisible();
  const chooser = app.getByLabel("File with your SkeletonKey");
  await chooser.setInputFiles(file);
  await expect(box(app)).toHaveValue(key);
  await expect(app.getByRole("alert")).toHaveCount(0);
  // The browser says "cancel" when no other file was chosen. That is not Escape.
  await chooser.setInputFiles(file);
  await expect(box(app)).toHaveValue(key);
  await button(app, "Import").click();
  await expect(app.locator(".login .author")).toHaveText(name);
});

test("a wrong key does not log in, and says why", async ({ app }) => {
  const other = Buffer.alloc(32, 7).toString("base64");
  await login(app, "hello");
  await expect(app.getByRole("alert")).toContainText("not a complete SkeletonKey");
  await box(app).fill(key.replace(secret, other));
  await button(app, "Import").click();
  await expect(app.getByRole("alert")).toContainText("damaged, or it is for another board");
  await expect(app.locator(".login .author")).toHaveCount(0);
  await button(app, "Cancel").click();
  await expect(app.getByRole("dialog")).toHaveCount(0);
  await expect(button(app, "Import ID")).toBeVisible();
});

test("reloading the page logs out", async ({ page, app }) => {
  await login(app);
  await expect(button(app, "Log out")).toBeVisible();
  await page.reload();
  await expect(button(app, "Import ID")).toBeVisible();
});
