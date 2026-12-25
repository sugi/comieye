import { execFileSync } from "node:child_process";
import { copyFileSync, linkSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Page } from "@playwright/test";
import { commitLinks, expect, isRunning, signIn, startProgram, test as base, testBook, type Started } from "./app.ts";
import { fill, row, sortKey } from "./rows.ts";

interface Fixtures {
  /** Folder for the data of the program. It is removed afterwards. */
  dir: string;
  open: () => Promise<Started>;
}

const test = base.extend<Fixtures>({
  dir: async ({}, use, info) => {
    mkdirSync(info.outputDir, { recursive: true });
    await use(info.outputDir);
    rmSync(info.outputDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  },
  open: async ({ page, dir }, use) => {
    const running: Started[] = [];
    await use(async () => {
      const s = await startProgram([], dir);
      running.push(s);
      await signIn(page, s);
      await page.goto(s.url);
      return s;
    });
    for (const s of running) s.process.kill("SIGKILL");
  },
});

const setRoots = (dir: string, ...roots: string[]) => writeFileSync(join(dir, "settings.toml"), `[library]\nroots = ${JSON.stringify(roots)}\n`);
function put(root: string, name: string, book = "jpeg-grey.zip") {
  mkdirSync(dirname(join(root, name)), { recursive: true });
  copyFileSync(testBook(book), join(root, name));
}

const list = (page: Page) => page.getByRole("listbox", { name: "Books" });
const count = (page: Page) => page.locator(".count");
const state = (page: Page) => page.locator(".state");
const search = (page: Page) => page.getByRole("searchbox");
const selected = (page: Page) => page.locator(".tile[aria-selected=true] .title");
const crumbs = (page: Page) => page.locator("nav");
const folder = (page: Page, name: string) => page.locator(".library > .virtual button").filter({ has: page.getByText(name, { exact: true }) });

/** Titles in view from the first to the last, and where the first one is. */
const view = (page: Page) => page.evaluate(async () => {
  // Scrolling is drawn in the next frame.
  await new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)));
  const box = document.querySelector("[role=listbox]")!, { top, bottom } = box.getBoundingClientRect();
  const tiles = [...box.querySelectorAll(".tile")].map((e) => ({ r: e.getBoundingClientRect(), title: e.querySelector(".title")?.textContent ?? null }))
    .filter(({ r }) => r.bottom > top + 1 && r.top < bottom - 1).sort((a, b) => a.r.top - b.r.top || a.r.left - b.r.left);
  return { titles: tiles.map((t) => t.title), top: tiles[0]?.r.top, scroll: box.scrollTop, elements: box.querySelectorAll(".tile").length };
});
const titles = async (page: Page) => (await view(page)).titles;
const scrollTo = (page: Page, part: number) => list(page).evaluate((e, part) => { e.scrollTop = part * e.scrollHeight; }, part);
async function settled(page: Page) {
  await expect(list(page)).toBeVisible();
  await expect.poll(async () => { const t = await titles(page); return t.length > 0 && t.every(Boolean); }).toBe(true);
}

const BOOKS = 100_000;
const title = (i: number) => row(i).name.replace(".zip", "");

test("100,000 books: scroll to the end, search, read a book and come back, while thumbnails are made", async ({ page, dir, open }) => {
  test.setTimeout(90_000);
  const root = join(dir, "books");
  mkdirSync(root);
  setRoots(dir, root);
  // One file cannot have 100,000 links.
  const files = Array.from({ length: 5 }, (_, i) => join(dir, `${i}.zip`));
  for (const f of files) copyFileSync(testBook("jpeg-grey.zip"), f);
  const stamps = files.map((f) => { const s = statSync(f, { bigint: true }); return { size: Number(s.size), mtime: s.mtimeNs }; });
  for (let i = 0; i < BOOKS; i++) {
    const { folder, name } = row(i);
    if (i % 20 === 0) mkdirSync(join(root, folder), { recursive: true });
    linkSync(files[i % 5]!, join(root, folder, name));
  }
  commitLinks(root);
  fill(dir, root, BOOKS, (i) => stamps[i % 5]!);

  const s = await open();
  await expect(count(page)).toHaveText("100,000 books");
  await expect(state(page)).toContainText("Covers", { timeout: 30_000 });
  await settled(page);
  expect((await view(page)).elements).toBeLessThan(100);

  await scrollTo(page, 1);
  await settled(page);
  const last = [...Array(BOOKS).keys()].map(title).reduce((a, b) => (sortKey(a) > sortKey(b) ? a : b));
  expect((await titles(page)).at(-1)).toBe(last);
  // The covers in view are made before the many others.
  await expect.poll(() => page.locator(".tile img").count(), { timeout: 15_000 }).toBeGreaterThan(0);
  await expect(state(page)).toContainText("Covers");

  await search(page).fill("ﾄﾞﾗｺﾞﾝ 真夜中 -第01巻 zip");
  const matches = Array.from({ length: BOOKS }, (_, i) => title(i)).filter((t) => /ドラゴン/.test(t) && /真夜中/.test(t) && !/第01巻/.test(t));
  await expect(count(page)).toHaveText(`${matches.length.toLocaleString("en")} books`);
  await page.getByRole("combobox").selectOption({ label: "Name, Z to A" });
  await expect.poll(async () => (await titles(page))[0]).toBe(last);

  await scrollTo(page, 0.4);
  await settled(page);
  const before = await view(page);
  // Not through Playwright's own click, which scrolls to show the whole book.
  const box = (await page.locator(".tile", { hasText: before.titles.at(-1)! }).boundingBox())!;
  await page.mouse.click(box.x + 40, box.y + 20);
  await expect(page.locator(".stage[data-pages]")).toBeVisible();
  await expect(page).toHaveTitle(before.titles.at(-1)!);
  await page.keyboard.press("Escape");
  await settled(page);
  const after = await view(page);
  expect(after).toEqual(before);
  await expect(selected(page)).toHaveText(before.titles.at(-1)!);
  await expect(search(page)).toHaveValue("ﾄﾞﾗｺﾞﾝ 真夜中 -第01巻 zip");
  await expect(page.getByRole("combobox")).toHaveValue("1");
  await expect(count(page)).toHaveText(`${matches.length.toLocaleString("en")} books`);
  await expect(state(page)).toContainText("Covers");

  const child = Number(execFileSync("pgrep", ["-P", String(s.process.pid), "-f", "thumbs --child"], { encoding: "utf8" }));
  expect(Number(readFileSync(`/proc/${child}/stat`, "utf8").split(") ")[1]!.split(" ")[16])).toBe(19);
  s.process.kill("SIGKILL");
  await expect.poll(() => isRunning(child), { timeout: 5000 }).toBe(false);
});

test("books found by a scan appear without moving the rows in view", async ({ page, dir, open }) => {
  const root = join(dir, "books");
  setRoots(dir, root);
  for (let i = 10; i < 90; i++) put(root, `book ${i}.zip`);
  await open();
  await expect(count(page)).toHaveText("80 books");
  await expect.poll(() => page.locator(".tile img").count(), { timeout: 15_000 }).toBeGreaterThan(3);
  await list(page).evaluate((e) => { e.scrollTop = 1500; });
  await settled(page);
  const before = await view(page);
  // Two rows of new books before the ones in view. The window has 6 in a row.
  for (let i = 1; i <= 12; i++) put(root, `a ${i}.zip`);
  await page.getByRole("button", { name: "Scan now" }).click();
  await expect(count(page)).toHaveText("92 books");
  await expect.poll(async () => (await view(page)).scroll).not.toBe(before.scroll);
  await settled(page);
  const after = await view(page);
  expect([after.titles, after.top]).toEqual([before.titles, before.top]);
  await scrollTo(page, 0);
  await expect.poll(async () => (await titles(page))[0]).toBe("a 1");
});

test("rows in view stay when books are added before them a few at a time", async ({ page, dir, open }) => {
  const root = join(dir, "books");
  setRoots(dir, root);
  for (let i = 10; i < 90; i++) put(root, `book ${i}.zip`);
  await open();
  await expect(count(page)).toHaveText("80 books");
  await list(page).evaluate((e) => { e.scrollTop = 1500; });
  await settled(page);
  const before = await view(page);
  for (const [from, to] of [[1, 4], [5, 8], [9, 12]] as const) {
    for (let i = from; i <= to; i++) put(root, `a ${i}.zip`);
    await page.getByRole("button", { name: "Scan now" }).click();
    await expect(count(page)).toHaveText(`${80 + to} books`);
    await settled(page);
  }
  const after = await view(page);
  expect([after.titles, after.top]).toEqual([before.titles, before.top]);
});

test("the order is still there after the program was started again", async ({ page, dir, open }) => {
  fill(dir, "/nowhere", 40);
  const order = page.getByRole("combobox"), first = await open();
  await expect(count(page)).toHaveText("40 books");
  await order.selectOption({ label: "Name, Z to A" });
  await settled(page);
  const before = await titles(page);
  first.process.kill("SIGKILL");
  // At another port, as in the desktop window.
  expect((await open()).url).not.toBe(first.url);
  await expect(count(page)).toHaveText("40 books");
  await settled(page);
  await expect(order.locator("option:checked")).toHaveText("Name, Z to A");
  expect(await titles(page)).toEqual(before);
});

test("folders, sort orders and keys", async ({ page, dir, open }) => {
  fill(dir, "/nowhere", 400);
  await open();
  await expect(count(page)).toHaveText("400 books");
  await folder(page, "鈴木花 3").click();
  await expect(count(page)).toHaveText("100 books");
  await expect(crumbs(page)).toHaveText("Library›鈴木花 3");
  const series = row(200).folder.split("/")[1]!;
  await folder(page, series).click();
  await expect(count(page)).toHaveText("20 books");
  await expect.poll(async () => (await titles(page))[0]).toBe(title(200));

  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(selected(page)).toHaveText(title(201));
  await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText(title(205));
  for (let i = 0; i < 9; i++) await page.keyboard.press("ArrowDown");
  await expect(selected(page)).toHaveText(title(217));
  await expect(selected(page)).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(new RegExp(`#/read/${row(216).id}$`));
  // The generated rows have no files.
  await expect(page.getByText("cannot open /nowhere")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(selected(page)).toHaveText(title(216));
  await expect(crumbs(page)).toHaveText(`Library›鈴木花 3›${series}`);

  await page.keyboard.press("/");
  await page.keyboard.type('"第07巻');
  await expect(count(page)).toHaveText("1 book");
  await page.keyboard.press("Enter");
  await expect(selected(page)).toHaveText(title(206));
  await search(page).fill("nothing like this");
  await expect(page.getByText("No book matches.")).toBeVisible();
  await search(page).fill("");
  await crumbs(page).getByRole("button", { name: "Library" }).click();
  await expect(count(page)).toHaveText("400 books");

  const largest = Array.from({ length: 400 }, (_, i) => i).sort((a, b) => b * 7919 % 90_000_000 - a * 7919 % 90_000_000)[0]!;
  await page.getByRole("combobox").selectOption({ label: "Size, largest first" });
  await expect.poll(async () => (await titles(page))[0]).toBe(title(largest));
  await page.getByRole("combobox").selectOption({ label: "Name, A to Z" });
  await expect.poll(async () => (await titles(page))[0]).toBe("[Mori Ken 2] Lost 猫 6 第01巻");
});

test("the folder list stays at the folder that was opened", async ({ page, dir, open }) => {
  fill(dir, "/nowhere", 8000);
  await open();
  await expect(count(page)).toHaveText("8,000 books");
  const { folder: last } = row(7900), author = last.split("/")[0]!;
  await expect(folder(page, "Ａ．Ｋｉｍ 7")).toBeVisible();
  await page.locator(".library > .virtual").evaluate((e) => { e.scrollTop = e.scrollHeight; });
  await expect(folder(page, "Ａ．Ｋｉｍ 7")).toHaveCount(0);
  await expect(folder(page, author)).toBeInViewport();
  await folder(page, author).click();
  await expect(crumbs(page)).toHaveText(`Library›${author}`);
  await page.getByRole("button", { name: "↑ Library" }).click();
  await expect(crumbs(page)).toHaveText("Library");
  await expect(folder(page, author)).toBeInViewport();
  await page.getByRole("link", { name: "History" }).click();
  await expect(list(page)).toHaveCount(0);
  await page.evaluate(() => { location.hash = "#/"; });
  await expect(folder(page, author)).toBeInViewport();
});

test("on a narrow screen the folders open over the books, and the last of 100,000 can be reached", async ({ browser, dir }) => {
  fill(dir, "/nowhere", BOOKS);
  const s = await startProgram([], dir);
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 3 });
  try {
    await signIn(page, s);
    await page.goto(s.url);
    await expect(count(page)).toHaveText("100,000 books");
    await scrollTo(page, 1);
    await settled(page);
    expect((await titles(page)).at(-1)).toBe("[高橋葉 998] 真夜中のドラゴン 4987 第20巻");
    await expect(folder(page, "Ａ．Ｋｉｍ 7")).toBeHidden();
    await page.getByRole("button", { name: "Folders" }).click();
    await folder(page, "Ａ．Ｋｉｍ 7").click();
    await expect(count(page)).toHaveText("100 books");
    await page.locator(".tile").nth(5).click();
    await expect(page).toHaveURL(/#\/read\/\d+$/);
  } finally {
    s.process.kill("SIGKILL");
    await page.close();
  }
});

test("text of an input method is searched for once it is finished", async ({ page, dir, open }) => {
  fill(dir, "/nowhere", 100);
  await open();
  await expect(count(page)).toHaveText("100 books");
  await search(page).focus();
  const keys = await page.context().newCDPSession(page);
  await keys.send("Input.imeSetComposition", { text: "だい０３", selectionStart: 4, selectionEnd: 4 });
  await expect(search(page)).toHaveValue("だい０３");
  await page.waitForTimeout(300);
  await expect(count(page)).toHaveText("100 books");
  await keys.send("Input.insertText", { text: "第０３" });
  await expect(count(page)).toHaveText("5 books");
});

test("a book that cannot be read shows why before it is opened", async ({ page, dir, open }) => {
  const root = join(dir, "books");
  setRoots(dir, root);
  put(root, "good.zip");
  writeFileSync(join(root, "bad.zip"), "PK\x03\x04 and then nonsense");
  await open();
  const bad = page.locator(".tile", { hasText: "bad" });
  await expect(bad).toContainText("Cannot be read");
  await bad.click();
  await expect(page.getByRole("dialog")).toContainText("cannot read this");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page).toHaveURL(/\/$/);
  await expect(selected(page)).toHaveText("bad");
  await list(page).focus();
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Open anyway" }).click();
  await expect(page).toHaveURL(/#\/read\/\d+$/);
});

test("an empty library leads to the settings, and a scan reads a changed file", async ({ page, dir, open }) => {
  await open();
  await expect(page.getByRole("link", { name: "Add your book folders" })).toHaveAttribute("href", "#/settings");
  const root = join(dir, "books");
  mkdirSync(root);
  setRoots(dir, root);
  await page.getByRole("button", { name: "Scan now" }).click();
  await expect(page.getByText("There are no books in the library folders yet.")).toBeVisible();
  put(root, "first.zip");
  await page.getByRole("button", { name: "Scan now" }).click();
  await expect(count(page)).toHaveText("1 book");
  await expect(page.locator(".tile img")).toBeVisible({ timeout: 10_000 });
  writeFileSync(join(dir, "settings.toml"), "[library]\nroots = 1\n");
  await page.getByRole("button", { name: "Scan now" }).click();
  await expect(state(page)).toContainText("settings.toml");
});

test("a thumbnail is kept by the browser only under its own version", async ({ page, dir, open }) => {
  const root = join(dir, "books");
  setRoots(dir, root);
  put(root, "a.zip");
  const s = await open();
  const src = await page.locator(".tile img").getAttribute("src", { timeout: 10_000 });
  const ask = async (path: string, cookie = `comieye=${s.token}`) => {
    const r = await fetch(new URL(path, s.url), { headers: { cookie } });
    return [r.status, r.headers.get("content-type"), r.headers.get("cache-control")];
  };
  expect(await ask(src!)).toEqual([200, "image/jpeg", "private, max-age=31536000, immutable"]);
  expect(await ask(`${src}0`)).toEqual([200, "image/jpeg", "no-store"]);
  expect((await ask(src!, "comieye=wrong"))[0]).toBe(401);
  expect((await ask("/api/books/999/thumb"))[0]).toBe(404);
});

test("a book has no menu while there is nothing in it", async ({ page, dir, open }) => {
  fill(dir, "/nowhere", 5);
  await page.route("**/api/actions", (r) => r.fulfill({ json: { trash: false, commands: [] } }));
  await open();
  await settled(page);
  await page.locator(".tile").first().hover();
  await expect(page.locator(".more").first()).toBeHidden();
  const native = page.evaluate(() => new Promise((ok) => addEventListener("contextmenu", (e) => ok(!e.defaultPrevented))));
  await page.locator(".tile").first().click({ button: "right" });
  expect(await native).toBe(true);
  await expect(page.getByRole("link", { name: "History" })).toHaveAttribute("href", "#/history");
});

test("a right-click beside the books opens no menu, and the menu key opens that of the selected book", async ({ page, dir, open }) => {
  fill(dir, "/nowhere", 5);
  await page.route("**/api/actions", (r) => r.fulfill({ json: { trash: true, commands: [] } }));
  await open();
  await settled(page);
  const menu = page.getByRole("menu"), box = (await list(page).boundingBox())!;
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  const chosen = await selected(page).textContent();
  await page.mouse.click(box.x + box.width - 40, box.y + box.height - 40, { button: "right" });
  await page.keyboard.press("ContextMenu");
  await expect(menu).toBeVisible();
  await expect(menu).toHaveCount(1);
  await expect(selected(page)).toHaveText(chosen!);
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await page.mouse.click(box.x + box.width - 40, box.y + box.height - 40, { button: "right" });
  await page.waitForTimeout(300);
  await expect(menu).toHaveCount(0);
  await page.locator(".tile").first().click({ button: "right" });
  await expect(menu).toBeVisible();
});
