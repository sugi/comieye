import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, readlinkSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, isRunning, signIn, startProgram, test as base, testBook, type Started } from "./app.ts";

interface Fixtures {
  /** Folder for the books, the data of the program and its trash. */
  dir: string;
  open: (commands?: [string, ...string[]][]) => Promise<Started>;
}

const test = base.extend<Fixtures>({
  dir: async ({}, use, info) => {
    mkdirSync(join(info.outputDir, "books"), { recursive: true });
    await use(info.outputDir);
    rmSync(info.outputDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  },
  open: async ({ page, dir }, use) => {
    const running: Started[] = [];
    await use(async (commands = []) => {
      writeFileSync(join(dir, "settings.toml"), [`[library]\nroots = [${JSON.stringify(join(dir, "books"))}]`,
        ...commands.map(([name, ...run]) => `[[commands]]\nname = ${JSON.stringify(name)}\nrun = ${JSON.stringify(run)}`)].join("\n"));
      const s = await startProgram([], dir);
      running.push(s);
      await signIn(page, s);
      await page.goto(s.url);
      return s;
    });
    for (const s of running) s.process.kill("SIGKILL");
  },
});

function put(dir: string, name: string, book = "jpeg-grey.zip") {
  const path = join(dir, "books", name);
  mkdirSync(dirname(path), { recursive: true });
  copyFileSync(testBook(book), path);
}
const call = async (s: Started, method: string, path: string, body?: unknown) => {
  const headers = { cookie: `comieye=${s.token}`, "content-type": "application/json" };
  const r = await fetch(new URL(`/api${path}`, s.url), { method, headers, ...(body === undefined ? {} : { body: JSON.stringify(body) }) });
  return { status: r.status, body: await r.json().catch(() => null) as any };
};
const books = async (s: Started) => new Map<string, number>((await call(s, "GET", "/library/books?limit=100")).body.books.map((b: any) => [b.name, b.id]));

const titles = (page: Page) => page.locator(".tile .title");
const tile = (page: Page, title: string) => page.locator(`.tile:has(.title:text-is(${JSON.stringify(title)}))`);
const dialog = (page: Page) => page.getByRole("dialog");
async function choose(page: Page, title: string, item: string) {
  await tile(page, title).hover();
  await tile(page, title).getByRole("button", { name: "Menu of" }).click();
  await page.getByRole("menuitem", { name: item }).click();
}

/** Puts everything in the trash back to where it was, as a file manager does. */
function restoreAll(trash: string) {
  for (const receipt of readdirSync(join(trash, "info"))) {
    const text = readFileSync(join(trash, "info", receipt), "utf8"), name = receipt.replace(/\.trashinfo$/, "");
    renameSync(join(trash, "files", name), decodeURIComponent(text.match(/^Path=(.*)$/m)![1]!));
    rmSync(join(trash, "info", receipt));
  }
}

test("a book goes to the trash after a question, and comes back with its history", async ({ page, dir, open }) => {
  const names = ["it's \"第01巻\" 100% & co.zip", "pages in a folder"];
  put(dir, `作者/${names[0]}`);
  put(dir, "other.zip", "png.zip");
  cpSync(testBook("folder book"), join(dir, "books", names[1]!), { recursive: true });
  const s = await open(), trash = join(dir, "share/Trash");
  await expect(titles(page)).toHaveCount(3);
  const ids = await books(s);
  for (const n of names) {
    const { session } = (await call(s, "POST", `/books/${ids.get(n)}/open`)).body;
    const report = { started_at: session.started_at, page: 2, turned_ms: 5000, pages_read: 3, active_ms: 9000, finished: false };
    expect((await call(s, "PUT", `/books/${ids.get(n)}/sessions/${session.id}`, report)).status).toBe(204);
  }

  for (const name of names) {
    const title = name.replace(".zip", "");
    await choose(page, title, "Move to trash…");
    await expect(dialog(page)).toContainText(`Move “${name}” to the trash?`);
    await expect(dialog(page)).toContainText(name === names[1] ? "The whole folder is moved." : "The reading history is kept.");
    // Enter answers with the button that keeps the book.
    await page.keyboard.press("Enter");
    await expect(dialog(page)).toHaveCount(0);
    await choose(page, title, "Move to trash…");
    await expect(dialog(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dialog(page)).toHaveCount(0);
    await expect(tile(page, title)).toBeVisible();
    expect(existsSync(join(trash, "files", name))).toBe(false);

    await choose(page, title, "Move to trash…");
    await dialog(page).getByRole("button", { name: "Move to trash" }).click();
    await expect(tile(page, title)).toHaveCount(0);
    expect(existsSync(join(trash, "files", name))).toBe(true);
  }
  await expect(page.locator(".count")).toHaveText("1 book");
  // The folder of the first book is empty now.
  await expect(page.locator(".library > .virtual button")).toHaveCount(0);

  restoreAll(trash);
  await expect(titles(page)).toHaveCount(3);
  expect(await books(s)).toEqual(ids);
  for (const n of names) {
    const history = (await call(s, "GET", `/books/${ids.get(n)}/sessions`)).body;
    expect(history.sessions).toEqual([expect.objectContaining({ pages_read: 3, active_ms: 9000 })]);
    expect((await call(s, "POST", `/books/${ids.get(n)}/open`)).body.start).toBe(2);
  }
});

test("the question tells which other books go, and a refusal is shown", async ({ page, dir, open }) => {
  put(dir, "series/1.zip");
  put(dir, "series/extra/2.zip", "png.zip");
  put(dir, "series/001.jpg", "folder book/001.jpg");
  await open();
  await expect(titles(page)).toHaveCount(3);
  await choose(page, "series", "Move to trash…");
  await expect(dialog(page)).toContainText("The whole folder is moved, with 2 other books inside it. The reading history is kept.");
  await dialog(page).getByRole("button", { name: "Cancel" }).click();

  // At the last moment, so that no scan can notice the change before.
  await page.route("**/trash", (r) => {
    if (r.request().method() === "POST") writeFileSync(join(dir, "books/series/1.zip"), "another file");
    return r.continue();
  });
  await choose(page, "1", "Move to trash…");
  await dialog(page).getByRole("button", { name: "Move to trash" }).click();
  await expect(dialog(page)).toContainText("has changed or is gone since the last scan");
  await dialog(page).getByRole("button", { name: "Close" }).click();
  expect(readFileSync(join(dir, "books/series/1.zip"), "utf8")).toBe("another file");
  expect(existsSync(join(dir, "share/Trash/files"))).toBe(false);
});

test("a RAR book in several volumes goes as a whole", async ({ page, dir, open }) => {
  const names = ["rar", "r00", "r01", "r02"].map((e) => `old-volumes.${e}`), volumes = join(import.meta.dirname, "../../testbooks/files/old-volumes");
  mkdirSync(join(dir, "books"), { recursive: true });
  for (const n of names) copyFileSync(join(volumes, n), join(dir, "books", n));
  await open();
  await expect(titles(page)).toHaveCount(1);
  await choose(page, "old-volumes", "Move to trash…");
  await expect(dialog(page)).toContainText("All 4 files of this book are moved.");
  await dialog(page).getByRole("button", { name: "Move to trash" }).click();
  await expect(titles(page)).toHaveCount(0);
  expect(readdirSync(join(dir, "books"))).toEqual([]);
  expect(readdirSync(join(dir, "share/Trash/files")).sort()).toEqual([...names].sort());
});

test("the unpacked files of a book go when it is moved to the trash", async ({ page, dir, open }) => {
  put(dir, "solid.7z", "solid.7z");
  put(dir, "other.7z", "long-solid.7z");
  const s = await open();
  await expect(titles(page)).toHaveCount(2);
  const ids = await books(s), temp = join(dir, "cache/unpacked");
  const unpacked = () => (existsSync(temp) ? readdirSync(temp) : []).filter((n) => n.startsWith(`book-${s.process.pid}-`));
  for (const id of ids.values()) expect((await call(s, "POST", `/books/${id}/open`))).toMatchObject({ status: 200 });
  // It starts in the background.
  await expect.poll(unpacked).toHaveLength(2);
  expect((await call(s, "POST", `/books/${ids.get("solid.7z")}/trash`)).status).toBe(204);
  await expect.poll(unpacked).toHaveLength(1);
  await expect(titles(page)).toHaveText(["other"]);
  expect((await call(s, "POST", `/books/${ids.get("solid.7z")}/open`)).status).toBe(404);
  expect((await call(s, "POST", `/books/${ids.get("other.7z")}/open`)).status).toBe(200);
});

const SCRIPT = `#!/bin/sh
out=$1; shift
mkdir "$out"
printf '%s\\0' "$@" >"$out/arguments"
ps -o sid= -p $$ >"$out/session"
for f in /proc/$$/fd/*; do readlink "$f"; done >"$out/files"
echo $$ >"$out/part"; mv "$out/part" "$out/pid"
[ -z "$WAIT" ] || while [ ! -e "$out/go" ]; do sleep 0.05; done
echo end >"$out/end"
`;

test("a command gets the exact path, and goes on after comieye has ended", async ({ page, dir, open }) => {
  const folder = "二語  作者 $HOME", name = "-it's \"第01巻\" `id` \\ & ;*.zip", script = join(dir, "my script");
  put(dir, `${folder}/${name}`);
  writeFileSync(script, SCRIPT);
  chmodSync(script, 0o755);
  const run = (out: string, ...first: string[]) => [...first, script, join(dir, out), "{path}", "{dir}", "{title}", "--name={title}"];
  const s = await open([["Short one", ...run("short")] as [string, ...string[]], ["Long one", ...run("long", "/usr/bin/env", "WAIT=1")] as [string, ...string[]]]);
  const read = (...at: string[]) => readFileSync(join(dir, ...at), "utf8");
  const title = name.replace(".zip", ""), path = join(dir, "books", folder, name);
  const expected = Buffer.from([path, dirname(path), title, `--name=${title}`].map((a) => `${a}\0`).join(""));

  await choose(page, title, "Short one");
  await expect.poll(() => existsSync(join(dir, "short/end"))).toBe(true);
  expect(readFileSync(join(dir, "short/arguments")).equals(expected)).toBe(true);
  // A command that has ended leaves nothing in the process table while comieye runs.
  await expect.poll(() => existsSync(`/proc/${Number(read("short/pid"))}`)).toBe(false);
  expect(isRunning(s.process.pid!)).toBe(true);

  await tile(page, title).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Long one" }).click();
  await expect.poll(() => existsSync(join(dir, "long/pid"))).toBe(true);
  expect(readFileSync(join(dir, "long/arguments")).equals(expected)).toBe(true);
  const pid = Number(read("long/pid"));
  expect(Number(read("long/session"))).toBe(pid);
  expect(read("long/files").trim().split("\n").filter((f) => f !== "/dev/null" && f !== script && !f.endsWith("/long/files"))).toEqual([]);
  expect(readlinkSync(`/proc/${pid}/fd/1`)).toBe("/dev/null");

  s.process.stdin!.end();
  await new Promise((ok) => s.process.once("exit", ok));
  expect([isRunning(pid), existsSync(join(dir, "long/end"))]).toEqual([true, false]);
  writeFileSync(join(dir, "long/go"), "");
  await expect.poll(() => existsSync(join(dir, "long/end"))).toBe(true);
});

test("a command that cannot start shows why", async ({ page, dir, open }) => {
  put(dir, "book.zip");
  await open([["Broken <b>one</b>", "/no/such/program", "{path}"]]);
  await choose(page, "book", "Broken <b>one</b>");
  await expect(dialog(page)).toContainText("Broken <b>one</b>");
  await expect(dialog(page)).toContainText("Cannot start /no/such/program. No such file or directory");
  await dialog(page).getByRole("button", { name: "Close" }).click();
  await expect(tile(page, "book")).toBeVisible();
});
