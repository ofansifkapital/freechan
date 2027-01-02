import { execFile } from "node:child_process";
import { readFileSync } from "node:fs";
import { promisify } from "node:util";
import type { Page } from "@playwright/test";
import { back, box, button, expect, field, folder, inside, key, login, logout, room, second, start, test, url } from "./board";

const file = `${folder}/member.key`;
// The whole lines between BEGIN and END, and the 32 secret bytes in them.
const lines = /KEY-----\n([^-]*)-----END/.exec(key)![1].split("\n").filter((line) => line.length === 70);
const inner = Buffer.from(/KEY-----\n([^-]*)-----END/.exec(key)![1], "base64");
const at = inner.indexOf(Buffer.from([0, 0, 0, 64])) + 4;
const secret = inner.subarray(at, at + 32);
const secrets = [...lines, secret.toString("latin1"), secret.toString("hex"), secret.toString("base64")];
/** The room on the node of the reader. */
const here = room.replace("https://freenet.org/open#", `${new URL(url).origin}/v1/contract/web/`);
const name = /^[a-z]+\.[0-9a-f]{6}$/;

// All share the login of this node.
test.describe.configure({ mode: "default" });
test.beforeEach(({ app }) => logout(app));

/** Freenet's own question, which stands above the page. */
const question = (page: Page) => page.locator("#__freenet_perm_overlay .fn-card");
const holds = (text: string) => secrets.some((secret) => text.includes(secret));

test("a member stays logged in, and only a yes to Freenet's question gives the key back", async ({ page, app }) => {
  expect(at).toBeGreaterThan(4);
  expect(lines.length).toBeGreaterThan(3);
  await login(app);
  await expect(app.locator(".login .author")).toHaveText(name);
  await expect(app.getByRole("dialog")).toHaveCount(0);
  const mine = await app.locator(".login .author").textContent();

  const seen: string[] = [];
  page.on("request", (request) => seen.push(request.url() + (request.postData() ?? "")));
  page.on("websocket", (socket) => {
    for (const way of ["framesent", "framereceived"] as const)
      socket.on(way as "framesent", ({ payload }) => seen.push(Buffer.from(payload).toString("latin1")));
  });
  await page.reload();
  await expect(app.locator(".login .author")).toHaveText(mine!);
  // The member stays logged in on other pages, under the same name.
  const title = "What did you repair this winter?";
  await app.getByRole("link", { name: title }).first().click();
  await expect(app.locator("h1")).toHaveText(title);
  await expect(app.locator("article.post .own").first()).toHaveText(` (${mine})`);

  await button(app, "export-id").click();
  await expect(question(page)).toContainText("Whoever gets it can write in your name for ever");
  await question(page).getByRole("button", { name: "No", exact: true }).click();
  await expect(app.getByRole("alert")).toContainText("You did not say yes");
  await button(app, "Close").click();
  expect(seen.length).toBeGreaterThan(0);
  expect(seen.filter(holds)).toEqual([]);
  for (const frame of page.frames()) expect(holds(await frame.content())).toBe(false);

  await button(app, "export-id").click();
  await question(page).getByRole("button", { name: "Show my key" }).click();
  await expect(box(app)).toHaveValue(key);
  // The test can see the key when it is on its way.
  expect(seen.filter(holds)).not.toEqual([]);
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

  await button(app, "log-out").click();
  await expect(app.getByRole("dialog")).toContainText("Do you have a copy of it, with the certificate below the secret key?");
  await button(app, "Cancel").click();
  await expect(button(app, "log-out")).toBeVisible();
  await logout(app);
  await page.reload();
  await expect(button(app, "import-id")).toBeVisible();
  await expect(app.locator(".login .author")).toHaveCount(0);

  await button(app, "import-id").click();
  await expect(box(app)).toHaveValue("");
  await box(app).press("Control+V");
  await expect(box(app)).toHaveValue(key);
  await page.keyboard.press("Escape");
  await expect(app.getByRole("dialog")).toHaveCount(0);
});

test("all tabs share the login", async ({ page, app }) => {
  const tab = await page.context().newPage();
  await tab.goto(page.url());
  const other = inside(tab);
  await expect(button(other, "import-id")).toBeVisible();
  await login(other);
  await expect(button(other, "log-out")).toBeVisible();
  await back(page);
  await expect(button(app, "log-out")).toBeVisible();
  await logout(app);
  // It can sign nothing any more, whether or not it noticed before the click.
  const good = other.locator("article").getByRole("button", { name: "good post", disabled: false, pressed: false }).nth(5);
  await good.click();
  await expect(other.getByRole("alert").first()).toHaveText(/You are logged out|log in to judge/);
  await back(tab);
  await expect(button(other, "import-id")).toBeVisible();
});

test("a member cannot push out another one, who may have no copy", async ({ page, app }) => {
  await button(app, "import-id").click();
  await box(app).fill(second);
  const tab = await page.context().newPage();
  await tab.goto(page.url());
  await login(inside(tab));
  const mine = await inside(tab).locator(".login .author").textContent();
  await button(app, "Import").click();
  await expect(app.getByRole("alert")).toContainText("Another member is logged in");
  await tab.reload();
  await expect(inside(tab).locator(".login .author")).toHaveText(mine!);
});

test("a window about one member does nothing to another one", async ({ page, app }) => {
  await login(app);
  const mine = await app.locator(".login .author").textContent();
  await button(app, "log-out").click();
  const tab = await page.context().newPage();
  await tab.goto(page.url());
  const other = inside(tab);
  await logout(other);
  await login(other, second);
  const theirs = await other.locator(".login .author").textContent();
  expect(theirs).not.toBe(mine);
  await back(page);
  await expect(app.locator(".login .author")).toHaveText(theirs!);
  await button(app, "I have a copy, log out").click();
  await expect(app.getByRole("alert")).toContainText("Somebody else is logged in now");
  await tab.reload();
  await expect(other.locator(".login .author")).toHaveText(theirs!);
});

test("what is written comes back when a member was logged out in another tab, but not for somebody else", async ({ page, app }) => {
  await login(app);
  await start(app, "A long text");
  const tab = await page.context().newPage();
  await tab.goto(page.url());
  const elsewhere = async () => {
    await logout(inside(tab));
    await back(page);
    await expect(button(app, "import-id")).toBeVisible();
    await expect(app.locator(".compose")).toHaveCount(0);
  };
  await elsewhere();
  await login(app);
  await expect(field(app, "Title")).toHaveValue("A long text");
  await expect(field(app, "Text")).toHaveValue("The first post.");
  await back(tab);
  await field(app, "Link to a file").fill("freenet:something");
  await elsewhere();
  await login(app, second);
  await expect(app.locator(".compose")).toBeVisible();
  await expect(field(app, "Text")).toHaveValue("");
  await expect(field(app, "Link to a file")).toHaveValue("");
});

test("a page follows a login in another tab only when its post is not on its way any more", async ({ page, app }) => {
  // What is opened while this is true never gets through. The page looks who is logged in on others.
  let holds = false;
  let answers = 0;
  const held: (() => void)[] = [];
  await page.routeWebSocket(/contract.command/, (socket) => {
    if (holds) return void held.push(() => socket.close());
    const node = socket.connectToServer();
    socket.onMessage((message) => node.send(message));
    node.onMessage((message) => {
      answers++;
      socket.send(message);
    });
  });
  await page.reload();
  await login(app);
  const mine = await app.locator(".login .author").textContent();
  // Only the page's own looks bring answers then.
  await button(app, "live:on").click();
  await start(app, "On its way");
  const tab = await page.context().newPage();
  await tab.goto(page.url());

  holds = true;
  await button(app, "Send").click();
  await expect(app.getByText("Sending the post ...")).toBeVisible();
  await expect.poll(() => held.length).toBeGreaterThan(0);
  holds = false;
  await logout(inside(tab));
  await login(inside(tab), second);
  const theirs = await inside(tab).locator(".login .author").textContent();
  expect(theirs).not.toBe(mine);

  const before = answers;
  await back(page);
  await expect.poll(() => answers).toBeGreaterThan(before);
  await page.waitForTimeout(1000);
  await expect(app.locator(".login .author")).toHaveText(mine!);
  await expect(app.getByText("Sending the post ...")).toBeVisible();

  for (const close of held) close();
  await expect(app.getByText("Sending the post ...")).toHaveCount(0);
  await expect(field(app, "Title")).toHaveValue("On its way");
  await back(page);
  await expect(app.locator(".login .author")).toHaveText(theirs!);
});

test("while a key is on its way, nothing pretends to stop it", async ({ page, app }) => {
  // The node hears it later.
  await page.routeWebSocket(/contract.command/, (socket) => {
    const node = socket.connectToServer();
    socket.onMessage((message) => void setTimeout(() => node.send(message), 1500));
  });
  await page.reload();
  await button(app, "import-id").click();
  await box(app).fill(key);
  await button(app, "Import").click();
  await expect(button(app, "Cancel")).toBeDisabled();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(app.locator(".login .author")).toHaveText(name);
  await expect(app.getByRole("dialog")).toHaveCount(0);
});

test("a page that gets no answer does not say that nobody is logged in, and asks again", async ({ page, app }) => {
  await login(app);
  let broken = true;
  await page.routeWebSocket(/contract.command/, (socket) => void (broken ? socket.close() : socket.connectToServer()));
  await page.reload();
  await expect(app.getByRole("link", { name: "front page" }).first()).toBeVisible();
  await page.waitForTimeout(3000);
  await expect(button(app, "import-id")).toHaveCount(0);
  broken = false;
  await expect(button(app, "log-out")).toBeVisible();
});

test("a key can come from a file", async ({ app }) => {
  await button(app, "import-id").click();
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

test("a new member makes a key here, and gets in with it and its certificate", async ({ page, app }) => {
  const sent: string[] = [];
  page.on("request", (request) => sent.push(request.url() + (request.postData() ?? "")));
  page.on("websocket", (socket) =>
    socket.on("framesent", ({ payload }) => sent.push(Buffer.from(payload).toString("latin1"))));
  await page.reload();
  await button(app, "new-id").click();
  const shown = app.getByRole("dialog").locator(".author");
  await expect(shown).toHaveText(name);
  const first = await shown.textContent();
  await button(app, "Another name").click();
  await expect(shown).not.toHaveText(first!);
  const mine = (await shown.textContent())!;
  expect(mine).toMatch(name);
  await button(app, "Take this name").click();
  await expect(app.getByRole("dialog")).toContainText(mine);
  // The page goes on only when the key is saved.
  const line = app.getByLabel("Line to send");
  await expect(app.getByLabel("Secret key")).toBeVisible();
  await expect(line).toHaveCount(0);
  await expect(button(app, "I have saved it")).toBeDisabled();
  const saving = page.waitForEvent("download");
  await app.getByRole("link", { name: "Save as a file" }).click();
  const saved = await saving;
  expect(saved.suggestedFilename()).toBe(`${mine}.txt`);
  const secret = readFileSync(await saved.path(), "utf8");
  expect(secret).toBe(await app.getByLabel("Secret key").inputValue());
  await button(app, "I have saved it").click();
  // Now nobody can send the wrong one.
  await expect(app.getByLabel("Secret key")).toHaveCount(0);
  await expect(app.getByRole("dialog")).toContainText(`your name on this board, ${mine}.`);
  const link = app.getByRole("dialog").getByRole("link", { name: "the room" });
  const opening = page.context().waitForEvent("page");
  await link.click();
  const river = await opening;
  await river.waitForURL(here);
  await river.close();
  const open = await line.inputValue();
  expect(open).toMatch(/^\/skellybot sign ssh-ed25519 AAAA\S+ [a-z]+\.[0-9a-f]{6}$/);
  expect(open.endsWith(` ${mine}`)).toBe(true);
  // Nothing of the secret left the page.
  const bytes = Buffer.from(/KEY-----\n([^-]*)-----END/.exec(secret)![1], "base64");
  const from = bytes.indexOf(Buffer.from([0, 0, 0, 64])) + 4;
  expect(from).toBeGreaterThan(4);
  const half = bytes.subarray(from, from + 32);
  expect(sent.length).toBeGreaterThan(0);
  const inText = secret.split("\n").filter((part) => part.length === 70);
  expect(inText.length).toBeGreaterThan(3);
  const forms = [...inText, ...inText.map(encodeURIComponent), half.toString("latin1"), half.toString("hex"), half.toString("base64")];
  expect(sent.filter((text) => forms.some((form) => text.includes(form)))).toEqual([]);

  // Days can pass until the certificate comes.
  await page.reload();
  const alert = app.getByRole("alert");
  const bring = async (certificate: string) => {
    await box(app).fill(secret + certificate);
    await button(app, "Import").click();
  };
  await button(app, "import-id").click();
  await app.getByLabel("File with your SkeletonKey").setInputFiles(await saved.path());
  await expect(box(app)).toHaveValue(secret);
  await bring("");
  await expect(alert).toContainText(`If you have it, add it below your secret key. If not, open the room and send this line there: ${open}`);
  await expect(alert.getByRole("link", { name: "the room" })).toHaveAttribute("href", new URL(here).pathname + new URL(here).search);
  const programs = `${process.env.CARGO_TARGET_DIR ?? "../../target"}/x86_64-unknown-linux-gnu/debug`;
  const { stdout: certificate } = await promisify(execFile)(`${programs}/freechan-admin`, ["certify", folder, open.replace("/skellybot sign ", "")]);
  await bring(second.slice(second.indexOf("-----BEGIN SKELETONKEY")));
  await expect(alert).toContainText("belongs to another key");
  await bring(certificate.replace(/AAAA.{200}/, (part) => part.slice(0, -9) + "AAAAAAAAA"));
  await expect(alert).toContainText("damaged");
  await expect(app.locator(".login .author")).toHaveCount(0);
  await bring(certificate);
  await expect(app.locator(".login .author")).toHaveText(mine);
  await expect(app.getByRole("dialog")).toHaveCount(0);
});

test("a new key can also be copied, with the button or by hand", async ({ page, app }) => {
  const save = button(app, "I have saved it");
  for (const byHand of [false, true]) {
    await button(app, "new-id").click();
    await button(app, "Take this name").click();
    await expect(save).toBeDisabled();
    if (byHand) {
      // One word is not a copy.
      await app.getByLabel("Secret key").dblclick();
      await page.keyboard.press("Control+C");
      await page.waitForTimeout(500);
      await expect(save).toBeDisabled();
      await page.keyboard.press("Control+A");
      await page.keyboard.press("Control+C");
    } else {
      await button(app, "Copy").click();
      await expect(button(app, "Copied")).toBeVisible();
    }
    const secret = await app.getByLabel("Secret key").inputValue();
    await save.click();
    await button(app, "Close").click();
    await button(app, "import-id").click();
    await box(app).press("Control+V");
    await expect(box(app)).toHaveValue(secret);
    await button(app, "Cancel").click();
  }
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
  await expect(button(app, "import-id")).toBeVisible();
});

test("without a login, a click only says so", async ({ app }) => {
  await app.locator("article").nth(10).locator("h2 a").click();
  const post = app.locator("article.post").first();
  const good = post.getByRole("button", { name: "good post" });
  await good.click();
  await expect(post.getByText("log in to judge")).toBeVisible();
  await expect(good).toHaveAttribute("aria-pressed", "false");
  await expect(post.getByText("log in to judge")).toHaveCount(0, { timeout: 6000 });
});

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

test("what is written stays while the member looks around, and log out clears it", async ({ app }) => {
  await login(app);
  await start(app, "Not sent");
  await field(app, "Name").fill("Capital");
  await button(app, "Send").click();
  await expect(app.locator(".compose").getByRole("alert")).toContainText("A name has at most 24 characters");
  await app.getByRole("link", { name: "front page" }).click();
  await app.getByRole("link", { name: "+ new thread" }).click();
  await expect(field(app, "Title")).toHaveValue("Not sent");
  await expect(field(app, "books")).toBeChecked();
  await expect(field(app, "Text")).toHaveValue("The first post.");
  await logout(app);
  await expect(app.locator(".compose")).toHaveCount(0);
  await login(app);
  await expect(field(app, "Title")).toHaveValue("");
  await expect(field(app, "Text")).toHaveValue("");
});
