import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, ReaderPage, test, testBook, type Started } from "./app.ts";
import { serve } from "./web.ts";

const file = (s: Started) => readFileSync(join(s.data, "settings.toml"), "utf8");
const state = (page: Page) => page.locator(".settings header output");
const open = (page: Page, s: Started, hash = "#/settings") => page.goto(new URL(`/${hash}`, s.url).href);

test("a folder is added in an empty library, and removed again", async ({ startWith, signIn, page }) => {
  const s = await startWith("# mine\n");
  const books = join(s.data, "my books");
  mkdirSync(books);
  copyFileSync(testBook("jpeg-grey.zip"), join(books, "one.zip"));
  await signIn(s);
  await page.goto(s.url);
  await page.getByRole("link", { name: "Add your book folders" }).click();
  const path = page.getByLabel("Path of a folder");
  await path.fill("/no/such/folder");
  await path.press("Enter");
  await expect(state(page)).toHaveText("Not saved: There is no folder /no/such/folder");
  await expect(path).toHaveValue("/no/such/folder");
  await path.fill(`${books}/`);
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.locator(".roots li span")).toHaveText([books]);
  await expect(path).toHaveValue("");
  expect(file(s)).toBe(`# mine\n\n[library]\nroots = [${JSON.stringify(books)}]\n`);
  await page.getByRole("link", { name: "Library" }).click();
  await expect(page.locator(".count")).toHaveText("1 book");

  await page.getByRole("link", { name: "Settings" }).click();
  await page.getByRole("button", { name: `Remove ${books}` }).click();
  await expect(page.locator(".roots li")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.locator(".count")).toHaveText("0 books");
});

test("values apply to the next book that is opened, and can be reset", async ({ startWith, signIn, page }) => {
  const s = await startWith("[view]\nspread = false # one page\n", testBook("jpeg-grey.zip"));
  await signIn(s);
  await open(page, s);
  await page.getByLabel("Spread", { exact: true }).check();
  await expect(state(page)).toHaveText("Saved");
  await page.getByLabel("Direction", { exact: true }).selectOption("Left to right");
  await page.getByLabel("Gamma", { exact: true }).fill("1.5");
  const speed = page.getByLabel("Speed of a held key", { exact: true });
  await speed.fill("20");
  await speed.press("Enter");
  await expect.poll(() => file(s)).toContain("pages_per_second = 20");
  expect(file(s)).toContain("spread = true # one page");
  expect(file(s)).toContain('direction = "ltr"');
  expect(file(s)).toContain("gamma = 1.5");

  await page.goto(s.url);
  const r = new ReaderPage(page);
  // The cover stands alone. Left to right, the lower number is on the left.
  await r.expectPages(0);
  await page.keyboard.press("PageDown");
  await r.expectPages(1, 2);
  await open(page, s);
  await expect(page.getByLabel("Gamma", { exact: true })).toHaveValue("1.5");
  const reset = page.getByRole("button", { name: "Reset Spread" });
  await reset.click();
  await expect(reset).toBeHidden();
  await expect(page.getByLabel("Spread", { exact: true })).not.toBeChecked();
  expect(file(s)).not.toContain("spread");
});

test("a value that comieye refuses is not stored", async ({ startWith, signIn, page }) => {
  const s = await startWith('[[commands]]\nname = "Look"\nrun = ["xdg-open", "{path}"]\n'), before = file(s);
  await signIn(s);
  await open(page, s);
  await expect(page.getByText("Look: xdg-open {path}")).toBeVisible();
  const address = page.getByLabel("Address and port", { exact: true });
  await address.fill("nowhere");
  await address.press("Enter");
  await expect(state(page)).toContainText("Not saved");
  await expect(address).toHaveValue("127.0.0.1:8424");
  const minutes = page.getByLabel("Stop when unused", { exact: true });
  await minutes.fill("0");
  await minutes.press("Enter");
  await minutes.press("Escape");
  await expect(minutes).toHaveValue("30");
  await expect(page.locator(".settings")).toBeVisible();
  expect(file(s)).toBe(before);
});

test("a change made in an editor is shown, and a mistake there is reported", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  await signIn(s);
  writeFileSync(join(s.data, "settings.toml"), "[view]\nspread = true\n");
  await open(page, s);
  await expect(page.getByLabel("Spread", { exact: true })).toBeChecked();
  writeFileSync(join(s.data, "settings.toml"), "[veiw]\n");
  await page.getByLabel("Enlarge", { exact: true }).check();
  await expect(state(page)).toContainText("settings.toml");
  await expect(page.getByLabel("Enlarge", { exact: true })).not.toBeChecked();
  expect(file(s)).toBe("[veiw]\n");
});

test("the last change is stored when the screen is left at once", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  await signIn(s);
  await open(page, s);
  await page.getByLabel("Gamma", { exact: true }).fill("2");
  await page.keyboard.press("Escape");
  await expect(page.locator(".settings")).toHaveCount(0);
  await expect.poll(() => file(s)).toContain("gamma = 2");
});

test("a browser gets no settings, and an empty library names the file", async ({ page }) => {
  const data = mkdtempSync(join(tmpdir(), "comieye-test-")), s = await serve(data, { host: "127.0.0.1" });
  try {
    await page.goto(s.url);
    await expect(page.getByText(join(data, "settings.toml"))).toBeVisible();
    await expect(page.getByRole("link", { name: "Settings" })).toHaveCount(0);
    await page.goto(new URL("/#/settings", s.url).href);
    await expect(page.getByText("Only the desktop window can change the settings.")).toBeVisible();
  } finally {
    s.process.kill("SIGKILL");
    rmSync(data, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }
});
