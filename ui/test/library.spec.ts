import { execFileSync, spawn } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, linkSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { commitLinks, expect, isRunning, program, signIn, startProgram, test, testBook, type Started } from "./app.ts";

/** A data folder with a library of a few books, for a program that is started later. */
function library(dir: string, books = 3) {
  const root = join(dir, "books");
  mkdirSync(root, { recursive: true });
  // Links, because the tests that interrupt a scan need thousands of books.
  for (let i = 0; i < books; i++) linkSync(testBook("jpeg-grey.zip"), join(root, `book ${i}.zip`));
  if (books > 100) commitLinks(root);
  writeFileSync(join(dir, "settings.toml"), `[library]\nroots = [${JSON.stringify(root)}]\n`);
  return root;
}

const call = async (s: Started, path: string, init: RequestInit = {}) => {
  const r = await fetch(new URL(`/api${path}`, s.url), { ...init, headers: { cookie: `comieye=${s.token}`, "content-type": "application/json" } });
  return { status: r.status, body: await r.json().catch(() => null) as any };
};
const rows = (dir: string) => JSON.parse(execFileSync("sqlite3", ["-json", join(dir, "library.db"),
  "SELECT id, name, pages, missing_since IS NOT NULL AS missing FROM books ORDER BY name"], { encoding: "utf8" }) || "[]") as
  { id: number; name: string; pages: number; missing: number }[];
const scan = (dir: string, ...args: string[]) => execFileSync(program, ["scan", ...args], { env: { ...process.env, COMIEYE_DATA: dir }, encoding: "utf8" });


test("changes in the library folder are noticed while the program runs", async ({}, info) => {
  const dir = info.outputDir, root = library(dir), s = await startProgram([], dir);
  try {
    const names = () => rows(dir).filter((r) => !r.missing).map((r) => `${r.name} ${r.pages}`);
    await expect.poll(names).toEqual(["book 0.zip 9", "book 1.zip 9", "book 2.zip 9"]);
    copyFileSync(testBook("png.zip"), join(root, "new.zip"));
    await expect.poll(names, { timeout: 10_000 }).toContain("new.zip 6");
    rmSync(join(root, "new.zip"));
    copyFileSync(testBook("broken-page.zip"), join(root, "new.zip"));
    await expect.poll(names, { timeout: 10_000 }).toContain("new.zip 5");
    rmSync(join(root, "book 1.zip"));
    await expect.poll(names, { timeout: 10_000 }).toEqual(["book 0.zip 9", "book 2.zip 9", "new.zip 5"]);
    renameSync(join(root, "new.zip"), join(root, "renamed.zip"));
    await expect.poll(names, { timeout: 10_000 }).toEqual(["book 0.zip 9", "book 2.zip 9", "renamed.zip 5"]);
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("scans go on after an update has replaced the program file", async ({}, info) => {
  const dir = info.outputDir, file = join(dir, "comieye");
  library(dir, 3);
  copyFileSync(program, file);
  chmodSync(file, 0o755);
  const s = await startProgram([], dir, file);
  try {
    await expect.poll(async () => (await call(s, "/scan")).body.running).toBe(false);
    rmSync(file);
    writeFileSync(file, "another version");
    copyFileSync(testBook("png.zip"), join(dir, "books/late.zip"));
    await call(s, "/scan", { method: "POST" });
    await expect.poll(() => rows(dir).length).toBe(4);
    expect((await call(s, "/scan")).body.error).toBe(null);
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("a request during a scan causes one more scan, and nothing is left after the program ends", async ({}, info) => {
  const dir = info.outputDir;
  library(dir, 3000);
  const s = await startProgram([], dir);
  await expect.poll(async () => (await call(s, "/scan")).body.running).toBe(true);
  const child = () => {
    try { return Number(execFileSync("pgrep", ["-P", String(s.process.pid), "-f", "scan --child"], { encoding: "utf8" })); } catch { return 0; }
  };
  await expect.poll(child).toBeGreaterThan(0);
  copyFileSync(testBook("png.zip"), join(dir, "books/late.zip"));
  await call(s, "/scan", { method: "POST" });
  await expect.poll(async () => (await call(s, "/scan")).body.running, { timeout: 15_000 }).toBe(false);
  expect(rows(dir)).toHaveLength(3001);

  for (let i = 0; i < 3000; i++) linkSync(testBook("png.zip"), join(dir, `books/more ${i}.zip`));
  commitLinks(dir);
  await call(s, "/scan", { method: "POST" });
  await expect.poll(child, { intervals: [2] }).toBeGreaterThan(0);
  const again = child();
  s.process.kill("SIGKILL");
  await expect.poll(() => isRunning(again), { timeout: 5000 }).toBe(false);
});

test("a killed scan ends with the same rows after the next one, while another process reads", async ({}, info) => {
  const dir = info.outputDir, whole = join(dir, "whole"), parts = join(dir, "parts");
  library(whole, 3000);
  library(parts, 3000);
  scan(whole, "--no-thumbnails");
  const c = spawn(program, ["scan", "--no-thumbnails"], { env: { ...process.env, COMIEYE_DATA: parts }, stdio: "ignore" });
  await expect.poll(() => { try { return rows(parts).length; } catch { return 0; } }, { intervals: [2] }).toBeGreaterThan(0);
  c.kill("SIGKILL");
  await new Promise((ok) => c.once("exit", ok));
  const stored = rows(parts).length;
  expect(stored).toBeLessThan(3000);
  expect(scan(parts, "--no-thumbnails")).toContain(`${3000 - stored} added`);
  const plain = (d: string) => rows(d).map(({ id: _, ...r }) => r);
  expect(plain(parts)).toEqual(plain(whole));
});

test("values set for one book do not change another", async ({}, info) => {
  const dir = info.outputDir;
  library(dir, 2);
  scan(dir);
  const s = await startProgram([], dir);
  try {
    const [a, b] = rows(dir).map((r) => r.id);
    expect((await call(s, `/books/${a}/settings/view.fit`, { method: "PUT", body: '"width"' })).body.own).toEqual({ "view.fit": "width" });
    expect((await call(s, `/books/${a}/open`, { method: "POST" })).body.settings.view.fit).toBe("width");
    expect((await call(s, `/books/${b}/open`, { method: "POST" })).body.settings.view.fit).toBe("both");
    for (const [key, value] of [["view.fit", '"wide"'], ["library.roots", "[]"], ["enhance.gamma", "0"]]) {
      expect((await call(s, `/books/${a}/settings/${key}`, { method: "PUT", body: value! })).status).toBe(400);
    }
    expect((await call(s, `/books/${a}/settings/view.fit`, { method: "DELETE" })).body.settings.view.fit).toBe("both");
    expect((await call(s, "/books/999/open", { method: "POST" })).status).toBe(404);
    rmSync(join(dir, "books/book 0.zip"));
    const gone = await call(s, `/books/${a}/open`, { method: "POST" });
    expect([gone.status, gone.body.error]).toEqual([404, expect.stringContaining("book 0.zip")]);
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("page sizes are stored at the first opening", async ({}, info) => {
  const dir = info.outputDir, s = await startProgram([testBook("wide-page.zip")], dir);
  try {
    const id = rows(dir)[0]!.id;
    await call(s, `/books/${id}/open`, { method: "POST" });
    const stored = () => execFileSync("sqlite3", [join(dir, "library.db"), "SELECT json_array_length(sizes) FROM page_info"], { encoding: "utf8" }).trim();
    await expect.poll(stored).toBe("10");
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("a mistake in the settings file is reported", async ({}, info) => {
  mkdirSync(info.outputDir, { recursive: true });
  writeFileSync(join(info.outputDir, "settings.toml"), "[view]\nfit = 1\n");
  const s = await startProgram([], info.outputDir);
  expect((s as unknown as { error: string }).error).toContain("settings.toml");
});

test("the estimate stores nothing", async ({}, info) => {
  const root = library(info.outputDir, 5);
  expect(scan(info.outputDir, "--print-estimate", root)).toContain("5 books found");
  expect(existsSync(join(info.outputDir, "library.db"))).toBe(false);
  expect(readFileSync(join(info.outputDir, "settings.toml"), "utf8")).toContain("roots");
});

test("a folder that is added to the settings is scanned and watched without a restart", async ({}, info) => {
  const dir = info.outputDir, s = await startProgram([], dir);
  try {
    expect((await call(s, "/scan")).body.running).toBe(false);
    const root = library(dir, 2);
    await expect.poll(() => rows(dir).length, { timeout: 20_000 }).toBe(2);
    copyFileSync(testBook("png.zip"), join(root, "later.zip"));
    await expect.poll(() => rows(dir).length, { timeout: 8_000 }).toBe(3);
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("the library tells what the last scan could not read, until a scan can read it", async ({ page }, info) => {
  const dir = info.outputDir, root = library(dir), disk = join(dir, "disk"), comics = join(disk, "comics");
  mkdirSync(comics, { recursive: true });
  linkSync(testBook("png.zip"), join(comics, "far.zip"));
  writeFileSync(join(dir, "settings.toml"), `[library]\nroots = ${JSON.stringify([root, comics])}\n`);
  const s = await startProgram([], dir), scanNow = page.getByRole("button", { name: "Scan now" }), leftOut = page.locator(".left-out");
  const folder = `The folder ${comics} is empty or cannot be read. Is its disk connected?`;
  const name = "1 file or folder was skipped, because its name is not UTF-8.";
  try {
    await signIn(page, s);
    await page.goto(s.url);
    await expect(page.locator(".count")).toHaveText("4 books");
    await expect(scanNow).toBeEnabled();
    await expect(leftOut).toBeHidden();

    renameSync(disk, join(dir, "unplugged"));
    const bad = Buffer.concat([Buffer.from(`${root}/`), Buffer.from([0xff])]);
    writeFileSync(bad, "");
    await scanNow.click();
    await expect(leftOut).toHaveText(`${folder} ${name}`);
    await expect(page.locator(".count")).toHaveText("4 books");

    // The next scan waits for this lock.
    const other = spawn("flock", [join(dir, "scan.lock"), "-c", "echo; read _"], { stdio: ["pipe", "pipe", "inherit"] });
    await new Promise((ok) => other.stdout.once("data", ok));
    rmSync(bad);
    await scanNow.click();
    await expect(page.locator(".state")).toHaveText("Scanning…");
    await expect(leftOut).toHaveText(`${folder} ${name}`);
    other.stdin.end();
    await expect(leftOut).toHaveText(folder);

    // The program itself notices that the disk is back.
    renameSync(join(dir, "unplugged"), disk);
    await expect(leftOut).toBeHidden({ timeout: 20_000 });
    await expect(page.locator(".state")).toHaveText("");
  } finally {
    s.process.kill("SIGKILL");
  }
});

test("unpacked books are deleted when the program is told to end", async ({}, info) => {
  const dir = info.outputDir, s = await startProgram([testBook("solid.7z")], dir);
  await call(s, "/books/1/open", { method: "POST" });
  const unpacked = () => { try { return readdirSync(join(dir, "cache/unpacked")).length; } catch { return 0; } };
  expect(unpacked()).toBe(1);
  s.process.kill("SIGTERM");
  await expect.poll(() => s.process.exitCode).toBe(130);
  expect(unpacked()).toBe(0);
});
