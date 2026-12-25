import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, ReaderPage, test, testBook, type Started } from "./app.ts";
import { serve } from "./web.ts";

const file = (s: Started) => readFileSync(join(s.data, "settings.toml"), "utf8");
const state = (page: Page) => page.locator(".settings header output");
const open = (page: Page, s: Started, hash = "#/settings") => page.goto(new URL(`/${hash}`, s.url).href);

/** Changes wait for `release` before they reach the program. `sent` holds their values, in order. */
async function hold(page: Page) {
  const sent: unknown[] = [];
  let release = () => {};
  const released = new Promise<void>((ok) => { release = ok; });
  await page.route("**/api/settings/*", async (route) => {
    sent.push(route.request().postDataJSON());
    await released;
    await route.continue();
  });
  return { sent, release };
}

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
  await expect(page.locator(".roots li")).toHaveCount(0);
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
  await expect(state(page)).toHaveText("Saved");
  await page.keyboard.press("Escape");
  await expect(page.locator(".count")).toHaveText("0 books");
});

test("a folder that was removed stays removed when the next one is removed before the answer", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  const [a, b, c] = ["a", "b", "c"].map((name) => join(s.data, name)) as [string, string, string];
  for (const folder of [a, b, c]) mkdirSync(folder);
  writeFileSync(join(s.data, "settings.toml"), `[library]\nroots = ${JSON.stringify([a, b, c])}\n`);
  await signIn(s);
  const { sent, release } = await hold(page);
  await open(page, s);
  await page.getByRole("button", { name: `Remove ${a}` }).click();
  await expect.poll(() => sent).toHaveLength(1);
  await page.getByRole("button", { name: `Remove ${b}` }).click();
  release();
  await expect.poll(() => sent).toHaveLength(2);
  expect(sent.at(-1)).toEqual([c]);
  await expect.poll(() => file(s)).toContain(`roots = ${JSON.stringify([c])}`);
  await expect(page.locator(".roots li span")).toHaveText([c]);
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

test("the answer to a change does not undo what is being typed", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  await signIn(s);
  const { sent, release } = await hold(page);
  await open(page, s);
  await page.getByLabel("Spread", { exact: true }).check();
  await expect.poll(() => sent).toHaveLength(1);
  const speed = page.getByLabel("Speed of a held key", { exact: true });
  await speed.fill("20");
  release();
  await expect(state(page)).toHaveText("Saved");
  await expect(speed).toHaveValue("20");
  await speed.press("Enter");
  await expect.poll(() => file(s)).toContain("pages_per_second = 20");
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
  // Not `check`, which fails when the box is already back as it was.
  await page.getByLabel("Enlarge", { exact: true }).click();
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

test("the last change is stored before the screens appear in another language", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  await signIn(s);
  await open(page, s);
  await page.getByLabel("Gamma", { exact: true }).fill("2");
  await page.getByLabel("Language", { exact: true }).selectOption("Deutsch");
  await expect(page.getByRole("heading", { name: "Einstellungen" })).toBeVisible();
  await expect(page.locator("#set-enhance-gamma")).toHaveValue("2");
  expect(file(s)).toContain("gamma = 2");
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

test("keys of the reader are changed by pressing them, and go back to the defaults", async ({ startWith, signIn, page }) => {
  const s = await startWith("", testBook("jpeg-grey.zip"));
  await signIn(s);
  await open(page, s);
  const add = async (label: string, key: string) => {
    await page.getByRole("button", { name: `Add a key: ${label}`, exact: true }).click();
    await page.keyboard.press(key);
  };
  await add("Next page", "j");
  await expect(state(page)).toHaveText("Saved");
  // Neither leaves the screen nor presses the button again.
  await add("Previous page", "Escape");
  await expect(state(page)).toHaveText("Saved. Esc was taken from \u201cEnd full screen, then back to the library\u201d.");
  await add("Last page", "Shift+Space");
  await expect(state(page)).toContainText("Shift+Space was taken from");
  await page.getByRole("button", { name: "Remove Page Down: Next page" }).click();
  await expect.poll(() => file(s)).toContain('next_page = ["j"]');
  expect(file(s)).toContain('previous_page = ["PageUp", "Escape"]');
  expect(file(s)).toContain("library = []");

  await page.goto(s.url);
  const r = new ReaderPage(page);
  await r.expectPages(0);
  await page.mouse.move(300, 300);
  await expect(page.getByRole("button", { name: "Library" })).toHaveAttribute("title", "Library");
  await page.keyboard.press("j");
  await r.expectPages(1);
  await page.keyboard.press("PageDown");
  await page.keyboard.press("j");
  await r.expectPages(2);
  await page.keyboard.press("Escape");
  await r.expectPages(1);
  await page.keyboard.press("Shift+Space");
  await r.expectPages(8);

  await open(page, s);
  await page.getByRole("button", { name: "Reset End full screen, then back to the library" }).click();
  await expect(state(page)).toContainText("Esc was taken from \u201cPrevious page\u201d");
  await page.getByRole("button", { name: "Reset all keys" }).click();
  await expect(page.getByRole("button", { name: "Reset all keys" })).toBeDisabled();
  await expect.poll(() => file(s)).not.toContain("= [");
});

test("a key that was added stays when another one is added before the answer", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  await signIn(s);
  const { sent, release } = await hold(page);
  await open(page, s);
  const add = page.getByRole("button", { name: "Add a key: Next page", exact: true });
  await add.click();
  await page.keyboard.press("j");
  await expect.poll(() => sent).toHaveLength(1);
  await add.click();
  await page.keyboard.press("k");
  release();
  await expect.poll(() => sent).toHaveLength(2);
  expect(sent.at(-1)).toEqual(["PageDown", "j", "k"]);
  await expect(page.getByRole("button", { name: "Remove J: Next page" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Remove K: Next page" })).toBeVisible();
});

test("a click elsewhere ends the waiting for a key", async ({ startWith, signIn, page }) => {
  const s = await startWith("");
  await signIn(s);
  await open(page, s);
  const add = page.getByRole("button", { name: "Add a key: Spread" });
  await add.click();
  await expect(add).toHaveText("Press a key\u2026");
  await page.getByRole("heading", { name: "Keys in the reader" }).click();
  await expect(add).toHaveText("+");
  await page.keyboard.press("q");
  await add.click();
  await page.keyboard.press("Control+Alt+q");
  await expect(page.getByRole("button", { name: "Remove Ctrl+Alt+Q: Spread" })).toBeVisible();
  await expect(state(page)).toHaveText("Saved");
  expect(file(s)).toBe('[keys]\nspread = ["s", "Ctrl+Alt+q"]\n');
});
