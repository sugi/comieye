import { execFileSync } from "node:child_process";
import { copyFileSync, linkSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { commitLinks, expect, ReaderPage, signIn, startProgram, test, testBook, type Started } from "./app.ts";

const call = async (s: Started, method: string, path: string, body?: unknown) => {
  const headers = { cookie: `comieye=${s.token}`, "content-type": "application/json" };
  const r = await fetch(new URL(`/api${path}`, s.url), { method, headers, ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
  if (!r.ok) throw new Error(`${path}: ${r.status} ${await r.text()}`);
  return r.json().catch(() => null) as Promise<any>;
};
const idOf = (s: Started) => Number(s.url.split("/").at(-1));
const query = (s: Started, sql: string) => JSON.parse(execFileSync("sqlite3", ["-json", join(s.data, "library.db"), sql], { encoding: "utf8" }) || "[]") as any[];
const position = (s: Started) => query(s, "SELECT page FROM positions")[0]?.page;
const pagesRead = (s: Started) => query(s, "SELECT pages_read FROM sessions ORDER BY started_at DESC")[0]?.pages_read;
const own = async (s: Started, id = idOf(s)) => (await call(s, "GET", `/books/${id}/settings`)).own;

async function show(page: Page, s: Started, id = idOf(s)) {
  await page.goto(new URL(`/#/read/${id}`, s.url).href);
  return new ReaderPage(page);
}

/** A program with a library of copies of one book. Returns their ids. */
async function library(dir: string, copies: number) {
  const root = join(dir, "books");
  mkdirSync(root, { recursive: true });
  for (let i = 0; i < copies; i++) copyFileSync(testBook("jpeg-grey.zip"), join(root, `book ${i}.zip`));
  writeFileSync(join(dir, "settings.toml"), `[library]\nroots = [${JSON.stringify(root)}]\n`);
  const s = await startProgram([], dir);
  const ids = () => query(s, "SELECT id FROM books ORDER BY name").map((r) => r.id as number);
  await expect.poll(ids).toHaveLength(copies);
  return { s, ids: ids() };
}

test("a killed browser loses neither the position nor the pages that were read", async ({ start, playwright }) => {
  const s = await start(testBook("long.zip"));
  const server = await playwright.chromium.launchServer();
  const browser = await playwright.chromium.connect(server.wsEndpoint());
  const page = await browser.newPage();
  await signIn(page, s);
  const r = await show(page, s);
  await r.expectPages(0);
  await expect.poll(() => pagesRead(s)).toBe(1);

  const reports: number[] = [];
  page.on("request", (q) => { if (q.method() === "PUT") reports.push(q.postDataJSON().page); });
  await page.keyboard.down("Space");
  await expect.poll(async () => (await r.drawn())[0]).toBeGreaterThan(50);
  await page.keyboard.up("Space");
  const last = (await r.drawn())[0]!;
  await page.waitForTimeout(2000);
  server.process().kill("SIGKILL");
  expect([position(s), pagesRead(s)]).toEqual([last, 2]);
  expect(reports).toEqual([last]);

  const again = await playwright.chromium.launch();
  const other = await again.newPage();
  await signIn(other, s);
  await (await show(other, s)).expectPages(last);
  await again.close();
});

test("turning pages without a pause stores the position now and then", async ({ read, page }) => {
  const r = await read("long.zip");
  await r.expectPages(0);
  const reports: number[] = [];
  page.on("request", (q) => { if (q.method() === "PUT") reports.push(q.postDataJSON().page); });
  const end = Date.now() + 8000;
  for (let turns = 0; Date.now() < end; turns++) {
    await page.keyboard.press("PageDown");
    await page.waitForTimeout(100);
  }
  expect(reports.length).toBeGreaterThanOrEqual(1);
  expect(reports.length).toBeLessThanOrEqual(2);
});

test("leaving the reader right after a turn stores the position", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  await signIn(s);
  let r = await show(page, s);
  await r.expectPages(0);
  await page.keyboard.press("End");
  await r.expectPages(8);
  await page.keyboard.press("PageUp");
  await r.expectPages(7);
  await page.keyboard.press("Escape");
  await expect.poll(() => position(s)).toBe(7);
  r = await show(page, s);
  await r.expectPages(7);
  await page.keyboard.press("PageUp");
  await r.expectPages(6);
  await page.goto("about:blank");
  await expect.poll(() => position(s)).toBe(6);
  r = await show(page, s);
  await r.expectPages(6);
  await page.keyboard.press("PageUp");
  await r.expectPages(5);
  // Headless Chromium never hides a page by itself.
  await page.evaluate(() => {
    Object.defineProperty(document, "hidden", { value: true });
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect.poll(() => position(s), { timeout: 700 }).toBe(5);
});

test("switching spreads or shifting the pairs twice keeps the same page on screen and stored", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  await signIn(s);
  const r = await show(page, s);
  await r.expectPages(0);
  for (let i = 0; i < 4; i++) await page.keyboard.press("PageDown");
  await r.expectPages(4);
  await expect.poll(() => position(s)).toBe(4);
  for (let i = 0; i < 3; i++) {
    await page.keyboard.press("s");
    await r.expectPages(4, 3);
    await page.keyboard.press("x");
    await r.expectPages(5, 4);
    await page.keyboard.press("x");
    await r.expectPages(4, 3);
    await page.keyboard.press("s");
    await r.expectPages(4);
  }
  await page.waitForTimeout(1500);
  expect(position(s)).toBe(4);
  // Opening the book as spreads does not move the position either.
  await page.keyboard.press("s");
  await r.expectPages(4, 3);
  await page.reload();
  await r.expectPages(4, 3);
  await page.waitForTimeout(1500);
  expect(position(s)).toBe(4);
  await page.keyboard.press("s");
  await r.expectPages(4);
  // A turn is a real move.
  await page.keyboard.press("s");
  await r.expectPages(4, 3);
  await page.keyboard.press("PageDown");
  await r.expectPages(6, 5);
  await expect.poll(() => position(s)).toBe(5);
});

test("history works on a page without a secure context, as on a phone", async ({ start, playwright }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  const browser = await playwright.chromium.launch({ args: ["--host-resolver-rules=MAP comieye.test 127.0.0.1"] });
  const page = await browser.newPage(), there = { ...s, url: s.url.replace("127.0.0.1", "comieye.test") };
  await signIn(page, there);
  const r = await show(page, there);
  await r.expectPages(0);
  expect(await page.evaluate(() => isSecureContext)).toBe(false);
  await expect.poll(() => pagesRead(s)).toBe(1);
  await page.keyboard.press("PageDown");
  await r.expectPages(1);
  await page.goto("about:blank");
  await expect.poll(() => position(s)).toBe(1);
  await page.goto(new URL("/#/history", there.url).href);
  await expect(page.locator(".recent li")).toHaveText(/Page 2 of 9/);
  await browser.close();
});

test("opening a book for a moment changes nothing", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip")), id = idOf(s);
  await call(s, "PUT", `/books/${id}/sessions/1`, { started_at: Date.now() - 60_000, page: 5, turned_ms: 0, pages_read: 3, active_ms: 9000, finished: false });
  await call(s, "PUT", `/books/${id}/settings/reading.open_at`, "start");
  await signIn(s);
  await (await show(page, s)).expectPages(0);
  await page.keyboard.press("Escape");
  await expect(page.locator(".stage")).toHaveCount(0);
  await page.waitForTimeout(500);
  expect(position(s)).toBe(5);
  expect(query(s, "SELECT id FROM sessions")).toHaveLength(1);
});

test("a book is finished when its last page was read, and then starts at the beginning", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip")), id = idOf(s);
  await signIn(s);
  let r = await show(page, s);
  await r.expectPages(0);
  await page.keyboard.press("s");
  await page.keyboard.press("End");
  await r.expectPages(8, 7);
  await expect.poll(async () => (await call(s, "GET", `/books/${id}/sessions`)).finished).toBe(1);
  await page.keyboard.press("Escape");
  r = await show(page, s);
  await r.expectPages(0);
  await page.keyboard.press("PageDown");
  await r.expectPages(2, 1);
  await page.keyboard.press("Escape");
  await expect.poll(() => position(s)).toBe(1);
  await (await show(page, s)).expectPages(2, 1);
});

test("a book that is left open for long goes on in a new session", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  await signIn(s);
  await page.clock.install();
  const r = await show(page, s);
  await page.clock.runFor(100);
  await r.expectPages(0);
  await page.clock.runFor(1500);
  await expect.poll(() => pagesRead(s)).toBe(1);
  await page.clock.fastForward(8 * 3_600_000);
  await page.keyboard.press("PageDown");
  await page.clock.runFor(100);
  await r.expectPages(1);
  await page.clock.runFor(1500);
  await expect.poll(() => query(s, "SELECT pages_read, active_ms / 60000 AS minutes FROM sessions ORDER BY id"))
    .toEqual([{ pages_read: 1, minutes: 3 }, { pages_read: 1, minutes: 0 }]);
});

test("changes in the reader are kept for this book only", async ({ page }, info) => {
  const { s, ids: [a, b] } = await library(info.outputDir, 2);
  try {
    await signIn(page, s);
    let r = await show(page, s, a);
    await r.expectPages(0);
    for (const key of ["s", "x", "d", "u"]) await page.keyboard.press(key);
    await call(s, "PUT", `/books/${a}/settings/reading.open_at`, "start");
    for (let i = 0; i < 2; i++) await page.keyboard.press("PageDown");
    await r.expectPages(2, 3);
    const stored = { "view.spread": true, "view.shift": true, "view.direction": "ltr", "view.allow_upscale": true, "reading.open_at": "start" };
    await expect.poll(() => own(s, a)).toEqual(stored);
    await expect.poll(() => position(s)).toBe(2);
    await page.keyboard.press("Escape");

    r = await show(page, s, b);
    await r.expectPages(0);
    await page.keyboard.press("PageDown");
    await r.expectPages(1);
    expect(await own(s, b)).toEqual({});

    r = await show(page, s, a);
    await r.expectPages(0);
    for (let i = 0; i < 2; i++) await page.keyboard.press("PageDown");
    await r.expectPages(2, 3);
    expect(await own(s, a)).toEqual(stored);
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("the buttons change the same values as the keys", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  await signIn(s);
  const r = await show(page, s);
  await r.expectPages(0);
  await page.mouse.move(300, 300);
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await expect(button("Right to left")).toHaveAttribute("aria-pressed", "true");
  for (const name of ["Enlarge", "Spread", "Shift pages", "Right to left"]) await button(name).click();
  await expect.poll(() => own(s)).toEqual({ "view.allow_upscale": true, "view.spread": true, "view.shift": true, "view.direction": "ltr" });
  for (const name of ["Enlarge", "Spread", "Shift pages"]) await expect(button(name)).toHaveAttribute("aria-pressed", "true");
  await expect(button("Right to left")).toHaveAttribute("aria-pressed", "false");
  await expect.poll(async () => (await r.box()).h).toBe(900);
  for (const key of ["u", "s", "x", "d"]) await page.keyboard.press(key);
  for (const name of ["Enlarge", "Spread", "Shift pages"]) await expect(button(name)).toHaveAttribute("aria-pressed", "false");
  await expect(button("Right to left")).toHaveAttribute("aria-pressed", "true");
});

test("quick changes end with the last value stored, also on a slow connection", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  await signIn(s);
  const delays = [400, 200];
  await page.route("**/settings/*", async (route) => {
    const ms = delays.shift() ?? 0;
    await new Promise((ok) => setTimeout(ok, ms));
    await route.continue();
  });
  const r = await show(page, s);
  await r.expectPages(0);
  for (const key of ["f", "f", "s", "s", "s"]) await page.keyboard.press(key);
  await expect.poll(() => own(s)).toEqual({ "view.fit": "height", "view.spread": true });
  await page.waitForTimeout(600);
  expect(await own(s)).toEqual({ "view.fit": "height", "view.spread": true });
});

test("the panel shows the values of the book and puts them back", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  await signIn(s);
  const r = await show(page, s);
  await r.expectPages(0);
  await page.keyboard.press("s");
  await page.keyboard.press("o");
  const panel = page.locator(".book-settings");
  const reset = (name: string) => panel.getByRole("button", { name: `Use the global value: ${name}` });
  await expect(panel.getByLabel("Spread", { exact: true })).toHaveValue("true");
  await expect(reset("Spread")).toBeVisible();
  await expect(reset("Size on screen")).toBeHidden();

  await panel.getByLabel("Size on screen", { exact: true }).selectOption("Fit width");
  await panel.getByLabel("Open at", { exact: true }).selectOption("First page");
  await expect.poll(() => own(s)).toEqual({ "view.spread": true, "view.fit": "width", "reading.open_at": "start" });
  await expect.poll(async () => (await r.box()).w).toBe(600);
  await page.keyboard.press("PageDown");
  await r.expectPages(2, 1);

  await reset("Spread").click();
  await r.expectPages(1);
  await reset("Size on screen").click();
  await reset("Open at").click();
  await expect.poll(() => own(s)).toEqual({});
  await expect(panel.getByLabel("Size on screen", { exact: true })).toHaveValue("both");
  await expect(panel.getByLabel("Open at", { exact: true })).toHaveValue("resume");
  await expect(panel.getByRole("button")).toHaveCount(0);
});

test("a value that cannot be stored stays on screen until the book is closed", async ({ start, signIn, page }) => {
  const s = await start(testBook("jpeg-grey.zip"));
  await signIn(s);
  await page.route("**/settings/view.direction", (route) => route.fulfill({ status: 500, json: { error: "The disk is full" } }));
  const r = await show(page, s);
  await r.expectPages(0);
  await page.keyboard.press("o");
  const panel = page.locator(".book-settings");
  await page.keyboard.press("d");
  await expect(panel.getByText("Not stored: The disk is full")).toBeVisible();
  await expect(panel.getByLabel("Direction", { exact: true })).toHaveValue("ltr");
  await page.keyboard.press("ArrowRight");
  await r.expectPages(1);
  await page.keyboard.press("s");
  await expect.poll(() => own(s)).toEqual({ "view.spread": true });
  await expect(panel.getByText("Not stored")).toBeHidden();
});

test("the panel shows the sessions of this book", async ({ page }, info) => {
  const { s, ids: [a, b] } = await library(info.outputDir, 2);
  try {
    const session = { started_at: Date.now() - 86_400_000, page: 8, turned_ms: 60_000, pages_read: 9, active_ms: 3_900_000, finished: true };
    await call(s, "PUT", `/books/${a}/sessions/1`, session);
    await call(s, "PUT", `/books/${a}/sessions/2`, { ...session, started_at: Date.now() - 3_600_000, pages_read: 1, active_ms: 5000 });
    await call(s, "PUT", `/books/${b}/sessions/3`, { ...session, pages_read: 777 });
    await signIn(page, s);
    await (await show(page, s, a)).expectPages(0);
    await page.keyboard.press("o");
    const history = page.locator(".sessions");
    await expect(history).toContainText("Finished 2 times");
    await expect(history.locator("li")).toHaveText([/under 1 min, 1 page, finished$/, /1 h 5 min, 9 pages, finished$/]);
    await history.getByRole("link").click();
    await expect(page.getByRole("heading", { name: "Reading history" })).toBeVisible();
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("the panel scrolls with the wheel and can be closed on a phone", async ({ start, signIn, page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const s = await start(testBook("jpeg-grey.zip"));
  for (let i = 1; i <= 30; i++) {
    await call(s, "PUT", `/books/${idOf(s)}/sessions/${i}`, { started_at: Date.now() - i * 3_600_000, page: 3, turned_ms: 0, pages_read: 1, active_ms: 0, finished: false });
  }
  await signIn(s);
  const r = await show(page, s);
  await r.expectPages(3);
  await page.keyboard.press("o");
  await expect(page.locator(".sessions li")).toHaveCount(30);
  await page.mouse.move(195, 600);
  await page.mouse.wheel(0, 300);
  await expect.poll(() => page.locator(".book-settings").evaluate((e) => e.scrollTop)).toBe(300);
  await r.expectPages(3);
  await page.getByRole("button", { name: "Book settings" }).click();
  await expect(page.locator(".book-settings")).toBeHidden();
});

test.describe("in Tokyo", () => {
  test.use({ timezoneId: "Asia/Tokyo", locale: "en-GB" });

  test("the history screen lists recent books and adds up local months", async ({ page }, info) => {
    const { s, ids: [a, b, c] } = await library(info.outputDir, 3);
    try {
      const read = (book: number, session: number, started: string, pages_read: number, minutes: number, finished = false) =>
        call(s, "PUT", `/books/${book}/sessions/${session}`,
          { started_at: Date.parse(started), page: finished ? 8 : 4, turned_ms: 1000, pages_read, active_ms: minutes * 60_000, finished });
      await read(a!, 1, "2025-10-31T14:59:00Z", 1, 10);
      await read(b!, 2, "2025-10-31T15:01:00Z", 20, 90, true);
      await read(c!, 3, "2025-11-30T14:59:00Z", 300, 30);
      await read(b!, 4, "2025-12-31T14:59:00Z", 4000, 60, true);
      await signIn(page, s);
      await page.goto(new URL("/#/history", s.url).href);
      await expect(page.locator(".months tbody tr")).toHaveText(
        [/^December 2025\s*1 h 0 min\s*4,000\s*1$/, /^November 2025\s*2 h 0 min\s*320\s*1$/, /^October 2025\s*10 min\s*1\s*0$/]);
      const books = page.locator(".recent li");
      await expect(books).toHaveText([/^book 1\s*Finished, 31 Dec 2025, 23:59$/, /^book 2\s*Page 5 of 9, 30 Nov 2025, 23:59$/, /^book 0\s*Page 5 of 9, /]);
      await books.nth(1).getByRole("link").click();
      await new ReaderPage(page).expectPages(4);
      await page.goto(new URL("/#/history", s.url).href);
      await expect(books).toHaveCount(3);
      await page.keyboard.press("Escape");
      await expect(page.locator(".history")).toHaveCount(0);
    } finally {
      s.process.kill("SIGKILL");
    }
  });
});

test("reading is stored while a scan writes", async ({ page }, info) => {
  const { s, ids: [a] } = await library(info.outputDir, 1);
  try {
    await signIn(page, s);
    const r = await show(page, s, a);
    await r.expectPages(0);
    for (let i = 0; i < 6000; i++) linkSync(testBook("jpeg-grey.zip"), join(info.outputDir, `books/more ${i}.zip`));
    commitLinks(info.outputDir);
    await call(s, "POST", "/scan");
    let during = 0;
    for (let i = 1; (await call(s, "GET", "/scan")).running; i++) {
      const pages_read = i;
      await call(s, "PUT", `/books/${a}/sessions/5`, { started_at: Date.now(), page: i % 9, turned_ms: 0, pages_read, active_ms: i, finished: false });
      during = i;
    }
    expect(during).toBeGreaterThan(5);
    expect(query(s, "SELECT pages_read FROM sessions WHERE id = 5")).toEqual([{ pages_read: during }]);
    await page.keyboard.press("End");
    await r.expectPages(8);
    await page.keyboard.press("Escape");
    await expect.poll(() => position(s)).toBe(8);
  } finally {
    s.process.kill("SIGKILL");
  }
});
