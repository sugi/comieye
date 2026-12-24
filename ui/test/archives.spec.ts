import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, isRunning, program, ReaderPage, signIn, startProgram, test, testBook } from "./app.ts";

/** Folders of unpacked books. */
const unpacked = (data: string) => {
  const dir = join(data, "cache/unpacked");
  return existsSync(dir) ? readdirSync(dir).map((d) => join(dir, d)) : [];
};
const shownPages = (page: Page) => page.evaluate(() =>
  (globalThis as any).comieyeBench.shown.map((s: any) => s[3].map((p: any) => p.page)) as number[][]);

for (const [book, pages] of [["plain.rar", 10], ["solid.rar", 10], ["packed-solid-rar4.rar", 5],
  ["packed-solid-rar5.rar", 5], ["plain.7z", 10], ["solid.7z", 10], ["long-solid.7z", 200]] as const) {
  test(`${book} turns to the end, jumps and goes back`, async ({ read, page }) => {
    const r = await read(book);
    await r.expectPages(0);
    await page.keyboard.down("Space");
    await r.expectPages(pages - 1);
    await page.keyboard.up("Space");
    expect((await shownPages(page)).flat()).toEqual(Array.from({ length: pages }, (_, i) => i));
    await page.mouse.move(300, 300);
    await page.getByLabel("Page", { exact: true }).fill("3");
    await r.expectPages(2);
    await page.keyboard.press("End");
    await r.expectPages(pages - 1);
    await page.keyboard.press("Home");
    await r.expectPages(0);
  });
}

test.describe("while a solid book is unpacked", () => {
  // One after another, so that the book is made only once.
  test.describe.configure({ mode: "default" });
  let dir = "", slow = "";
  test.beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), "comieye-slow-"));
    slow = join(dir, "slow.7z");
    execFileSync(join(program, "../testbooks"), ["slow", slow]);
  });
  test.afterAll(() => rmSync(dir, { recursive: true, force: true }));

  /** Opens a book for the first time with spreads on. */
  async function openAsSpreads(page: Page, book: string, data: string) {
    mkdirSync(data, { recursive: true });
    writeFileSync(join(data, "settings.toml"), "[view]\nspread = true\n");
    const s = await startProgram([book], data);
    await signIn(page, s);
    await page.goto(s.url);
    const r = new ReaderPage(page);
    await r.expectPages(0);
    return { s, r };
  }
  const missing = (data: string) => unpacked(data).every((d) => readdirSync(d).length < 10);
  const untilUnpacked = (data: string) => expect.poll(() => missing(data), { timeout: 20_000 }).toBe(false);

  test("the first page appears early and pages pair as in a ZIP", async ({ page }, info) => {
    const pairs = [];
    for (const book of [slow, testBook("wide-page.zip")]) {
      const data = join(info.outputDir, String(pairs.length)), { s, r } = await openAsSpreads(page, book, data);
      try {
        if (book === slow) expect(missing(data)).toBe(true);
        for (let i = 0; i < 6; i++) await page.keyboard.press("PageDown");
        if (book === slow) await untilUnpacked(data);
        await r.expectPages(9);
        for (let i = 0; i < 3; i++) await page.keyboard.press("PageUp");
        await r.expectPages(4);
        await page.keyboard.press("Home");
        await page.keyboard.down("PageDown");
        await r.expectPages(9);
        await page.keyboard.up("PageDown");
        expect(await r.wrongPages()).toEqual([]);
        pairs.push((await shownPages(page)).slice(-7));
      } finally {
        s.process.kill("SIGKILL");
      }
    }
    expect(pairs[0]).toEqual([[0], [2, 1], [3], [4], [6, 5], [8, 7], [9]]);
    expect(pairs[1]).toEqual(pairs[0]);
  });

  test("a jump waits for its page, and another jump replaces it", async ({ page }, info) => {
    const { s, r } = await openAsSpreads(page, slow, info.outputDir);
    try {
      await page.keyboard.press("End");
      await page.keyboard.press("Home");
      await page.keyboard.press("PageDown");
      await r.expectPages(2, 1);
      expect(missing(info.outputDir)).toBe(true);
      await page.keyboard.press("End");
      await page.keyboard.press("PageUp");
      await untilUnpacked(info.outputDir);
      await r.expectPages(8, 7);
    } finally {
      s.process.kill("SIGKILL");
    }
  });

  test("nothing is left after the program ends", async ({ page }, info) => {
    const { s } = await openAsSpreads(page, slow, info.outputDir);
    expect(unpacked(info.outputDir)).toHaveLength(1);
    expect(missing(info.outputDir)).toBe(true);
    s.process.stdin!.end();
    await expect.poll(() => s.process.exitCode, { timeout: 5000 }).toBe(0);
    expect(unpacked(info.outputDir)).toEqual([]);
  });
});

test("what a killed program leaves is removed at the next start, but not the books of a running one", async ({ page }, info) => {
  const data = info.outputDir;
  const open = async () => {
    const s = await startProgram([testBook("solid.rar")], data);
    await signIn(page, s);
    await page.goto(s.url);
    await new ReaderPage(page).expectPages(0);
    return s;
  };
  const killed = await open(), [left] = unpacked(data);
  const running = await open();
  expect(unpacked(data)).toHaveLength(2);
  killed.process.kill("SIGKILL");
  await expect.poll(() => isRunning(killed.process.pid!)).toBe(false);
  expect(existsSync(left!)).toBe(true);
  const next = await startProgram([], data);
  try {
    await expect.poll(() => existsSync(left!)).toBe(false);
    expect(unpacked(data)).toHaveLength(1);
    await page.keyboard.press("End");
    await new ReaderPage(page).expectPages(9);
  } finally {
    next.process.kill("SIGKILL");
    running.process.kill("SIGKILL");
  }
});

test("RAR, 7z and PDF books are found, read and opened again where they were left", async ({ page }, info) => {
  const dir = info.outputDir, books = ["solid.rar", "solid.7z", "image.pdf"];
  mkdirSync(join(dir, "books"), { recursive: true });
  for (const name of books) copyFileSync(testBook(name), join(dir, "books", `Kaibe ${name}`));
  writeFileSync(join(dir, "settings.toml"), `[library]\nroots = [${JSON.stringify(join(dir, "books"))}]\n`);
  let s = await startProgram([], dir);
  try {
    await signIn(page, s);
    await page.goto(s.url);
    const search = page.getByRole("searchbox"), titles = page.locator(".tile .title");
    const open = async (name: string) => {
      await search.fill(`kaibe ${name.split(".")[1]}`);
      await expect(titles).toHaveCount(1);
      await titles.first().click();
      return new ReaderPage(page);
    };
    await expect(titles).toHaveCount(books.length);
    for (const name of books) {
      const r = await open(name);
      await r.expectPages(0);
      // A page counts as read after one second.
      await page.waitForTimeout(1200);
      await page.keyboard.press("PageDown");
      await r.expectPages(1);
      await page.keyboard.press("PageDown");
      await r.expectPages(2);
      await page.keyboard.press("Escape");
      await expect(search).toBeVisible();
    }
    s.process.kill("SIGKILL");
    s = await startProgram([], dir);
    await signIn(page, s);
    await page.goto(s.url);
    for (const name of books) {
      await (await open(name)).expectPages(2);
      await page.keyboard.press("Escape");
      await expect(search).toBeVisible();
    }
    await page.goto(new URL("/#/history", s.url).href);
    for (const name of books) await expect(page.getByText(`Kaibe ${name.split(".")[0]}`).first()).toBeVisible();
  } finally {
    s.process.kill("SIGKILL");
  }
});
