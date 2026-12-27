import { readFileSync } from "node:fs";
import { box, button, expect, folder, key, login, test } from "./board";

const file = `${folder}/member.key`;
// The whole lines between BEGIN and END, and the 32 secret bytes in them.
const lines = /KEY-----\n([^-]*)-----END/.exec(key)![1].split("\n").filter((line) => line.length === 70);
const inner = Buffer.from(/KEY-----\n([^-]*)-----END/.exec(key)![1], "base64");
const at = inner.indexOf(Buffer.from([0, 0, 0, 64])) + 4;
const secret = inner.subarray(at, at + 32);
const secrets = [...lines, secret.toString("latin1"), secret.toString("hex"), secret.toString("base64")];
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
  await expect(app.locator("article.post .own").first()).toHaveText(` (${mine})`);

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

  expect(at).toBeGreaterThan(4);
  expect(lines.length).toBeGreaterThan(3);
  expect(sent.length).toBeGreaterThan(0);
  expect(sent.filter((each) => secrets.some((secret) => each.includes(secret)))).toEqual([]);
  for (const frame of page.frames()) {
    const content = await frame.content();
    expect(secrets.filter((secret) => content.includes(secret))).toEqual([]);
  }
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
  await login(app, "hello");
  await expect(app.getByRole("alert")).toContainText("not a complete SkeletonKey");
  await box(app).fill(key.replace(lines[3], [...lines[3]].reverse().join("")));
  await button(app, "Import").click();
  await expect(app.getByRole("alert")).toContainText("The secret part of this SkeletonKey is damaged");
  await box(app).fill(key.slice(0, key.indexOf("-----BEGIN SKELETONKEY CERTIFICATE")));
  await button(app, "Import").click();
  await expect(app.getByRole("alert")).toContainText("The certificate is missing");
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
