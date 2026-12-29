import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { createInterface } from "node:readline";
import { test as base, expect, type Page } from "@playwright/test";

export { expect };

const repository = join(import.meta.dirname, "../..");
export const program = process.env.COMIEYE_BIN ?? join(repository, "target/debug/comieye");
export const testBook = (name: string) => join(repository, "testbooks/out/set", name);

/** Copies a test book into a library folder. `name` can have folders in it. */
export function addBook(root: string, name: string, book = "jpeg-grey.zip") {
  const path = join(root, name);
  mkdirSync(dirname(path), { recursive: true });
  copyFileSync(testBook(book), path);
}

/** Removes a folder in which a program that was just killed may still write. */
export const remove = (dir: string) => rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });

/**
 * Call this after making thousands of hard links in `dir`, before anything there is stored. On btrfs an fsync goes through
 * every new name and all links of its file: with 100,000 names it stopped the whole computer for 10 minutes.
 */
export const commitLinks = (dir: string) => { execFileSync("sync", ["-f", dir]); };

export const isRunning = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } };

export interface Address { url: string; token: string }
export interface Started extends Address { process: ChildProcess; data: string }

/** Starts comieye and waits for the first line that it prints. */
export async function launch(file: string, args: string[], data: string, stdin: "pipe" | "ignore") {
  // The trash is in here too, so that no test can reach the one of the person who runs it.
  const env = { ...process.env, COMIEYE_DATA: data, XDG_DATA_HOME: join(data, "share") };
  const child: ChildProcess = spawn(file, args, { stdio: [stdin, "pipe", "inherit"], env });
  const line = await new Promise<string>((ok, ng) => {
    const lines = createInterface({ input: child.stdout! });
    lines.once("line", ok);
    lines.once("close", () => ng(new Error("comieye ended early")));
  });
  return { child, line };
}

export async function startProgram(args: string[], data: string, file = program): Promise<Started> {
  const { child, line } = await launch(file, ["app", ...args], data, "pipe");
  return { ...(JSON.parse(line) as Address), process: child, data };
}

/** Writes a settings file with these library folders. `more` follows them. */
export const setRoots = (data: string, roots: string | string[], more = "") =>
  writeFileSync(join(data, "settings.toml"), `[library]\nroots = ${JSON.stringify([roots].flat())}\n${more}`);

/** Number of the book that the program was started with. */
export const idOf = (s: Started) => Number(s.url.split("/").at(-1));

/** Sends a request to the API as the window does. */
export async function request(s: Started, method: string, path: string, body?: unknown) {
  const headers = { cookie: `comieye=${s.token}`, "content-type": "application/json" };
  const r = await fetch(new URL(`/api${path}`, s.url), { method, headers, ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
  return { status: r.status, body: await r.json().catch(() => null) as any };
}

/** The same, for a request that must succeed. Returns the body. */
export async function call(...[s, method, path, body]: Parameters<typeof request>) {
  const r = await request(s, method, path, body);
  if (r.status >= 300) throw new Error(`${path}: ${r.status} ${JSON.stringify(r.body)}`);
  return r.body;
}

/** Rows of the database in this data folder. */
export const query = (data: string, sql: string) =>
  JSON.parse(execFileSync("sqlite3", ["-json", join(data, "library.db"), sql], { encoding: "utf8" }) || "[]") as any[];

/** Drives the reader and knows which page numbers are drawn on screen. */
export class ReaderPage {
  page: Page;

  constructor(page: Page) {
    this.page = page;
  }

  /** Page numbers read from the pixels on screen, from left to right. Pages start at 0. */
  async drawn(): Promise<(number | null)[]> {
    return this.page.evaluate(() => {
      const b = (globalThis as any).comieyeBench;
      const last = b.shown.at(-1);
      return last[3].map((p: any) => (p.error ? null : b.readCode(document.querySelector("canvas"), p)));
    });
  }

  async expectPages(...pages: (number | null)[]) {
    await expect.poll(() => this.drawn().catch(() => "nothing yet")).toEqual(pages);
  }

  /** Every turn so far: its unit, and when it was shown in ms. */
  async turns(): Promise<{ unit: number; at: number }[]> {
    return this.page.evaluate(() => (globalThis as any).comieyeBench.shown.map(([unit, at]: number[]) => ({ unit, at })));
  }

  /** Size and place of the image in screen pixels. */
  async box() {
    return this.page.evaluate(() => {
      const r = document.querySelector("canvas")!.getBoundingClientRect(), d = devicePixelRatio;
      const v = (n: number) => Math.round(n * d * 10) / 10;
      return { x: v(r.x), y: v(r.y), w: v(r.width), h: v(r.height) };
    });
  }

  async wrongPages() {
    return this.page.evaluate(() => (globalThis as any).comieyeBench.wrong);
  }
}

/** The values of one colour drawn on screen, and how many screen pixels one row has. Red is 0, green is 1. */
export async function pixels(page: Page, colour: 0 | 1) {
  const [w, h, data] = await page.evaluate((colour) => {
    const c = document.querySelector("canvas")!, copy = new OffscreenCanvas(c.width, c.height), g = copy.getContext("2d")!;
    g.drawImage(c, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height).data;
    let text = "";
    for (let i = 0; i < d.length; i += 4) text += String.fromCharCode(d[i + colour]!);
    return [c.width, c.height, btoa(text)] as const;
  }, colour);
  return { w, h, data: Buffer.from(data, "base64") };
}

/** Makes the page act as the desktop window. */
export async function signIn(page: Page, address: Address) {
  await authorize(page, address);
  await watch(page);
}

export async function authorize(page: Page, { url, token }: Address) {
  await page.context().addCookies([{ name: "comieye", value: token, url: new URL(url).origin, httpOnly: true }]);
}

/** Notes the pages that are shown, for `ReaderPage`. */
export async function watch(page: Page) {
  await page.addInitScript({ path: join(repository, "bench/page.js") });
  await page.addInitScript(() => { (globalThis as any).comieyeBench.check = true; });
}

interface Fixtures {
  /** Folder of the test, for the data of the program. It is kept when the test fails. */
  dir: string;
  /** Starts the program, with its data in `dir` if no other folder is given. It is killed at the end, before `dir` is removed. */
  run: (args?: string[], data?: string, file?: string) => Promise<Started>;
  /** The same, and shows it in `page`. */
  open: (args?: string[], data?: string) => Promise<Started>;
  start: (...args: string[]) => Promise<Started>;
  startWith: (settings: string, ...args: string[]) => Promise<Started>;
  signIn: (to: Address) => Promise<void>;
  /** Opens a test book, with this text as the settings file. */
  read: (book: string, settings?: string) => Promise<ReaderPage>;
}

export const test = base.extend<Fixtures>({
  dir: async ({}, use, info) => {
    mkdirSync(info.outputDir, { recursive: true });
    await use(info.outputDir);
  },
  run: async ({ dir }, use) => {
    const running: Started[] = [];
    await use(async (args = [], data = dir, file) => {
      const s = await startProgram(args, data, file);
      running.push(s);
      return s;
    });
    for (const s of running) s.process.kill("SIGKILL");
  },
  open: async ({ page, run }, use) => {
    await use(async (args, data) => {
      const s = await run(args, data);
      await signIn(page, s);
      await page.goto(s.url);
      return s;
    });
  },
  start: async ({ startWith }, use) => {
    await use((...args) => startWith("", ...args));
  },
  startWith: async ({}, use) => {
    const running: Started[] = [];
    await use(async (settings, ...args) => {
      const data = mkdtempSync(join(tmpdir(), "comieye-test-"));
      writeFileSync(join(data, "settings.toml"), settings);
      const s = await startProgram(args, data);
      running.push(s);
      return s;
    });
    for (const s of running) {
      s.process.kill("SIGKILL");
      remove(s.data);
    }
  },
  signIn: async ({ page }, use) => {
    await use((to) => signIn(page, to));
  },
  read: async ({ page, startWith, signIn }, use) => {
    const readers: ReaderPage[] = [];
    await use(async (book, settings = "") => {
      const s = await startWith(settings, testBook(book));
      await signIn(s);
      await page.goto(s.url);
      const r = new ReaderPage(page);
      readers.push(r);
      return r;
    });
    for (const r of readers) expect(await r.wrongPages().catch(() => [])).toEqual([]);
  },
});
