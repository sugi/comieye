import { spawn } from "node:child_process";
import { mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { devices, type Page } from "@playwright/test";
import { expect, program, ReaderPage, signIn, startProgram, test as base, watch } from "./app.ts";
import { drag, library, limitNetwork, logIn, ownAddress, PASSWORD, serve, setPassword, tap, throughWire, type Served } from "./web.ts";

const BOOKS = { "海辺の猫 01.zip": "jpeg-grey.zip", "海辺の猫 02.zip": "long.zip", "Railway 01.zip": "wide-page.zip" };

interface Fixtures { web: (settings?: string, host?: string) => Promise<Served>; keep: (s: Served) => Served }

const test = base.extend<Fixtures>({
  keep: async ({}, use) => {
    const running: Served[] = [];
    await use((s) => { running.push(s); return s; });
    for (const s of running) s.process.kill("SIGKILL");
    for (const s of running) rmSync(s.data, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  },
  web: async ({ keep }, use) => {
    await use(async (settings, host) => keep(await serve(library(BOOKS, settings), host ? { host } : {})));
  },
});

// Emulated scaling reports the size of the window differently from a real phone.
const { defaultBrowserType: _, ...phone } = { ...devices["Pixel 7"]!, deviceScaleFactor: 1 };
test.use(phone);
/** As many pixels as a phone has, so that pages are as large as there. */
const PIXELS = { width: 1080, height: 2200 };

const book = (page: Page, name: string) => page.getByRole("option", { name });

/** Opens a book from the list and waits for its first page. */
async function read(page: Page, name: string) {
  await book(page, name).tap();
  const r = new ReaderPage(page);
  await r.expectPages(0);
  return r;
}

test("a phone logs in, searches, and turns pages by tap and swipe", async ({ web, page }) => {
  const s = await web();
  await logIn(page, s, "wrong horse");
  await expect(page.getByRole("alert")).toHaveText("Wrong password.");
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByLabel("Password").press("Enter");
  await expect(book(page, "Railway 01")).toBeVisible();
  await page.getByLabel("Search").fill("猫 01");
  await expect(page.locator(".count")).toHaveText("1 book");

  const r = await read(page, "海辺の猫 01"), toolbar = page.locator(".bar.top");
  await tap(page, 0.1);
  await r.expectPages(1);
  await tap(page, 0.3);
  await r.expectPages(2);
  await tap(page, 0.9);
  await r.expectPages(1);
  await drag(page, { from: [0.3, 0.5], to: [0.7, 0.52] });
  await r.expectPages(2);
  await drag(page, { from: [0.7, 0.5], to: [0.3, 0.48] });
  await r.expectPages(1);
  await expect(toolbar).toBeHidden();

  await tap(page, 0.5);
  await expect(toolbar).toBeVisible();
  await page.waitForTimeout(2500);
  await expect(toolbar).toBeVisible();
  await r.expectPages(1);
  await page.getByRole("button", { name: "Right to left" }).tap();
  await tap(page, 0.5);
  await expect(toolbar).toBeHidden();
  await tap(page, 0.9);
  await r.expectPages(2);
  await tap(page, 0.1);
  await r.expectPages(1);
  await drag(page, { from: [0.7, 0.5], to: [0.3, 0.5] });
  await r.expectPages(2);
  await drag(page, { from: [0.3, 0.5], to: [0.7, 0.5] });
  await r.expectPages(1);

  await tap(page, 0.5);
  await page.getByRole("button", { name: "Library" }).tap();
  await expect(book(page, "海辺の猫 01")).toBeVisible();
  expect(await r.wrongPages()).toEqual([]);
});

test("the next book starts without the toolbar of the last one", async ({ web, page }) => {
  await logIn(page, await web());
  const r = await read(page, "海辺の猫 01"), toolbar = page.locator(".bar.top");
  await tap(page, 0.5);
  await expect(toolbar).toBeVisible();
  await page.getByRole("button", { name: "Library" }).tap();
  await read(page, "Railway 01");
  await expect(toolbar).toBeHidden();
  await tap(page, 0.1);
  await r.expectPages(1);
  await tap(page, 0.5);
  await expect(toolbar).toBeVisible();
});

for (const [what, address] of [["page", "**/stream?*"], ["list of pages", "**/units?*"]] as const) {
  test(`a ${what} that cannot be loaded is tried again, and taps meanwhile skip nothing`, async ({ web, page }) => {
    await logIn(page, await web());
    await expect(book(page, "海辺の猫 01")).toBeVisible();
    let tries = 0;
    await page.route(address, (r) => { tries++; return r.abort(); });
    await book(page, "海辺の猫 01").tap();
    const r = new ReaderPage(page), notice = page.locator(".reader .notice");
    await expect(notice).toBeVisible();
    const before = tries;
    // It goes on by itself, and says so.
    await expect.poll(() => tries).toBeGreaterThan(before + 1);
    await expect(notice).toContainText("Trying again");
    for (let i = 0; i < 3; i++) await tap(page, 0.1);
    await expect(notice).toBeVisible();
    await page.unroute(address);
    await r.expectPages(0);
    await expect(notice).toBeHidden();
    await tap(page, 0.1);
    await r.expectPages(1);
  });
}

test("a lost connection delays a held key, and no page is skipped", async ({ web, page }) => {
  const wire = await throughWire(await web());
  await logIn(page, wire);
  const r = await read(page, "海辺の猫 02"), notice = page.locator(".reader .notice");
  await page.keyboard.down("Space");
  // Not with `expect.poll`. It waits longer each time, and on a busy computer the book could be at its end by then.
  await page.waitForFunction(() => (globalThis as any).comieyeBench.shown.at(-1)[0] > 20);
  wire.cut(true);
  await expect(notice).toBeVisible();
  const [at] = await r.drawn();
  expect(at).toBeLessThan(199);
  await page.waitForTimeout(700);
  await expect(notice).toBeVisible();
  wire.cut(false);
  await r.expectPages(199);
  await expect(notice).toBeHidden();
  await page.keyboard.up("Space");
  expect((await r.turns()).map((t) => t.unit)).toEqual(Array.from({ length: 200 }, (_, i) => i));
  wire.close();
});

test("a page ahead that cannot be loaded gives no message until it is reached", async ({ web, page }) => {
  await logIn(page, await web());
  const r = await read(page, "海辺の猫 02"), notice = page.locator(".reader .notice"), slider = page.getByLabel("Page", { exact: true });
  let last = 0;
  await page.route("**/stream?*", (r) => (Number(new URL(r.request().url()).searchParams.get("unit")) >= last ? r.abort() : r.continue()));
  // From here on, pages come from new requests.
  await page.keyboard.press("End");
  await expect(notice).toBeVisible();
  await page.keyboard.press("Home");
  await r.expectPages(0);
  await expect(notice).toBeHidden();
  expect(await slider.inputValue()).toBe("1");
  await page.keyboard.press("End");
  await expect(notice).toBeVisible();
  last = Infinity;
  await r.expectPages(199);
  await expect(notice).toBeHidden();
});

test("a login that ends while a book is read leads to the form", async ({ web, page }) => {
  const s = await web();
  await logIn(page, s);
  await read(page, "海辺の猫 02");
  setPassword(s.data, "battery staple");
  await page.keyboard.press("End");
  await expect(page.getByLabel("Password")).toBeVisible();
  await page.getByLabel("Password").fill("battery staple");
  await page.getByRole("button", { name: "Log in" }).tap();
  await expect(page.locator(".stage[data-pages]")).toBeVisible();
});

test("a phone moves a book to the trash once the settings allow it", async ({ web, page }) => {
  const s = await web("allow_delete_from_web = true"), books = join(s.data, "books"), trash = join(s.data, "share/Trash");
  await logIn(page, s);
  await expect(page.locator(".count")).toHaveText("3 books");
  await page.getByRole("button", { name: "Menu of Railway 01" }).tap();
  // Commands of the settings file stay with the desktop.
  await expect(page.getByRole("menuitem")).toHaveText(["Move to trash…"]);
  await page.getByRole("menuitem").tap();
  await page.getByRole("dialog").getByRole("button", { name: "Move to trash" }).tap();
  await expect(book(page, "Railway 01")).toHaveCount(0);
  await expect(page.locator(".count")).toHaveText("2 books");
  expect(readdirSync(books).sort()).toEqual(["海辺の猫 01.zip", "海辺の猫 02.zip"]);
  expect(readdirSync(join(trash, "files"))).toEqual(["Railway 01.zip"]);
});

test("short moves, long presses and two fingers do not turn pages", async ({ web, page }) => {
  await logIn(page, await web());
  const r = await read(page, "海辺の猫 01");
  await tap(page, 0.1);
  await r.expectPages(1);
  await drag(page, { from: [0.45, 0.5], to: [0.5, 0.5] });
  await drag(page, { from: [0.1, 0.2], to: [0.1, 0.8] });
  await drag(page, { from: [0.3, 0.5], to: [0.1, 0.5] }, { from: [0.6, 0.5], to: [0.9, 0.5] });
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: 20, y: 300 }] });
  await page.waitForTimeout(700);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await page.waitForTimeout(300);
  await r.expectPages(1);
  await expect(page.locator(".bar.top")).toBeHidden();
  expect(await page.evaluate(() => [visualViewport!.scale, scrollX, scrollY])).toEqual([1, 0, 0]);
});

test("one finger scrolls a page larger than the screen, and turns only at its side", async ({ web, page }) => {
  await logIn(page, await web("[view]\nfit = \"height\"\nallow_upscale = true"));
  const r = await read(page, "海辺の猫 01");
  const { width } = page.viewportSize()!, box = await r.box(), hidden = Math.round(box.w - width);
  expect(hidden).toBeGreaterThan(100);
  // A right-to-left page starts at its right side.
  expect(Math.abs(box.x + hidden)).toBeLessThan(2);
  await drag(page, { from: [0.4, 0.5], to: [0.6, 0.5] });
  const moved = (await r.box()).x - box.x;
  expect(Math.abs(moved - 0.2 * width)).toBeLessThan(0.05 * width);
  await drag(page, { from: [0.1, 0.5], to: [0.9, 0.5] });
  await expect.poll(async () => (await r.box()).x).toBe(0);
  await r.expectPages(0);
  await drag(page, { from: [0.3, 0.5], to: [0.7, 0.5] });
  await r.expectPages(1);
  // A tap goes through the page like the space key.
  expect(Math.abs((await r.box()).x + hidden)).toBeLessThan(2);
  await tap(page, 0.1);
  await expect.poll(async () => (await r.box()).x).toBe(0);
  await r.expectPages(1);
  await tap(page, 0.1);
  await r.expectPages(2);
});

/** Holds a key until enough pages were shown. Returns the size and quality that pages were asked for with. */
async function hold(page: Page, pages = 40) {
  const asked = new Set<string>();
  page.on("request", (q) => {
    const url = new URL(q.url()), get = (name: string) => url.searchParams.get(name);
    if (url.pathname.endsWith("/stream") && !get("count")) asked.add(`${get("scale")}/${get("quality")}`);
  });
  const before = await page.evaluate(() => (globalThis as any).comieyeBench.shown.length as number);
  const shown = () => page.evaluate((n) => (globalThis as any).comieyeBench.shown.slice(n).map((s: number[]) => s[0]) as number[], before - 1);
  await page.keyboard.down("Space");
  await expect.poll(async () => (await shown()).length).toBeGreaterThan(pages);
  await page.keyboard.up("Space");
  const order = await shown();
  expect(order).toEqual(order.map((_, i) => i));
  return [...asked];
}

/** Pixels of the image and of its place on screen. */
const pixels = (page: Page) => page.evaluate(() => {
  const c = document.querySelector("canvas")!;
  return { image: c.width, screen: Math.round(parseFloat(c.style.width) * devicePixelRatio) };
});

const isSharp = async (page: Page) => { const p = await pixels(page); return p.image === p.screen; };

for (const mbit of [10, 3]) {
  test(`a held key on a network with ${mbit} Mbit/s gets smaller images, and the page it stops at becomes sharp`, async ({ web, page }) => {
    await logIn(page, await web("[view]\nallow_upscale = true"));
    await page.setViewportSize(PIXELS);
    await expect(book(page, "海辺の猫 02")).toBeVisible();
    await limitNetwork(page, mbit);
    const r = await read(page, "海辺の猫 02");
    const asked = await hold(page);
    expect(asked.filter((q) => q !== "1/90").length, String(asked)).toBeGreaterThan(0);
    await expect.poll(() => isSharp(page)).toBe(true);
    expect(await r.wrongPages()).toEqual([]);
  });
}

test("on this computer nothing is made smaller", async ({ web, page }) => {
  await logIn(page, await web("[view]\nallow_upscale = true", "127.0.0.1"));
  await page.setViewportSize(PIXELS);
  await expect(book(page, "海辺の猫 02")).toBeVisible();
  await limitNetwork(page, 10);
  const r = await read(page, "海辺の猫 02");
  // The key starts a new stream, which would ask for less.
  await page.keyboard.press("End");
  await r.expectPages(199);
  await page.keyboard.press("Home");
  await r.expectPages(0);
  // In full size, about 3 pages arrive in a second.
  for (const asked of await hold(page, 15)) expect(asked).toBe("null/null");
});

test("a very slow network shows a small image first and then a sharp one", async ({ web, page }) => {
  await logIn(page, await web("[view]\nallow_upscale = true"));
  await expect(book(page, "海辺の猫 01")).toBeVisible();
  await page.setViewportSize(PIXELS);
  await limitNetwork(page, 1);
  const r = await read(page, "海辺の猫 01");
  const first = await pixels(page);
  expect(first.image).toBeLessThan(first.screen);
  await expect.poll(() => isSharp(page)).toBe(true);
  await r.expectPages(0);
});

test("a browser that does not tell exact sizes, such as Safari, shows pages too", async ({ web, page }) => {
  await page.addInitScript(() => {
    delete (ResizeObserverEntry.prototype as any).devicePixelContentBoxSize;
    const { observe } = ResizeObserver.prototype;
    ResizeObserver.prototype.observe = function (e, o) {
      if (o?.box === "device-pixel-content-box") throw new TypeError("not supported");
      observe.call(this, e, o);
    };
  });
  await logIn(page, await web());
  const r = await read(page, "海辺の猫 01");
  expect((await r.box()).w).toBe(page.viewportSize()!.width);
});

test("without a login a browser gets the form and nothing else", async ({ web, page }) => {
  const s = await web();
  const answers: string[] = [];
  page.on("response", (a) => answers.push(`${a.status()} ${new URL(a.url()).pathname}`));
  await page.goto(`${s.url}#/read/1`);
  await expect(page.getByLabel("Password")).toBeFocused();
  expect(answers.filter((a) => !a.includes("favicon")).sort()).toEqual(["200 /login/login.css", "200 /login/login.js", "401 /"]);
  const status = (path: string, init?: RequestInit) => page.evaluate(([path, init]) => fetch(path, init).then((r) => r.status), [path, init] as const);
  for (const path of ["/main.js", "/api/library", "/api/library/books?limit=10", "/api/books/1/thumb", "/api/scan"]) expect(await status(path)).toBe(401);
  expect(await status("/api/scan", { method: "POST" })).toBe(401);
  // The address stays, so the link opens its book after the login.
  await watch(page);
  await page.getByLabel("Password").fill(PASSWORD);
  await page.getByRole("button", { name: "Log in" }).click();
  await new ReaderPage(page).expectPages(0);
});

test("a login ends when the password changes, and with the button", async ({ web, page }) => {
  const s = await web();
  await logIn(page, s);
  await read(page, "海辺の猫 01");
  setPassword(s.data, "battery staple");
  await tap(page, 0.5);
  await page.getByRole("button", { name: "Library" }).tap();
  await expect(page.getByLabel("Password")).toBeVisible();
  await page.getByLabel("Password").fill("battery staple");
  await page.getByRole("button", { name: "Log in" }).tap();
  await page.getByRole("button", { name: "Log out" }).tap();
  await expect(page.getByLabel("Password")).toBeVisible();
  await page.reload();
  await expect(page.getByLabel("Password")).toBeVisible();
});

test("the desktop window and two browsers share one library", async ({ web, page, browser }) => {
  const s = await web(), desktop = await startProgram([], s.data);
  try {
    await logIn(page, s);
    const r = await read(page, "海辺の猫 01");
    for (let i = 1; i <= 3; i++) { await tap(page, 0.1); await r.expectPages(i); }
    await tap(page, 0.5);
    const stored = page.waitForResponse((a) => a.request().method() === "PUT" && a.url().includes("/sessions/"));
    await page.getByRole("button", { name: "Library" }).tap();
    await stored;

    const other = await (await browser.newContext(phone)).newPage(), window = await (await browser.newContext()).newPage();
    await logIn(other, s);
    await signIn(window, desktop);
    await window.goto(desktop.url);
    for (const p of [other, window]) {
      await expect(p.getByRole("button", { name: "Log out" })).toBeVisible({ visible: p === other });
      await book(p, "海辺の猫 01").click();
      await new ReaderPage(p).expectPages(3);
      await p.context().close();
    }
  } finally {
    desktop.process.kill();
  }
});

test("too many wrong passwords make the browser wait", async ({ web, page }) => {
  await logIn(page, await web(), "wrong horse 0");
  const button = page.getByRole("button", { name: "Log in" }), alert = page.getByRole("alert");
  for (let i = 1; i < 5; i++) {
    await expect(button).toBeEnabled();
    await page.getByLabel("Password").fill(`wrong horse ${i}`);
    await button.click();
    await expect(alert).toHaveText("Wrong password.");
  }
  await expect(button).toBeEnabled();
  await page.getByLabel("Password").fill(PASSWORD);
  await button.click();
  await expect(alert).toContainText("Too many wrong passwords");
  await expect(button).toBeDisabled();
  await expect(button).toBeEnabled();
  await button.click();
  await expect(book(page, "Railway 01")).toBeVisible();
});

test("a tab that nobody uses stops asking, and goes on when somebody comes back", async ({ web, page }) => {
  await page.clock.install();
  await logIn(page, await web());
  await expect(book(page, "Railway 01")).toBeVisible();
  let asked = 0;
  page.on("request", (q) => { if (q.url().endsWith("/api/scan")) asked++; });
  const minutes = async (n: number) => {
    asked = 0;
    for (let i = 0; i < n * 6; i++) { await page.clock.fastForward(10_000); await page.waitForTimeout(100); }
    return asked;
  };
  expect(await minutes(1)).toBeGreaterThan(3);
  await minutes(6);
  // On a slow computer the first scan and its thumbnails still run, and the tab asks until they end.
  await expect.poll(() => minutes(2)).toBe(0);
  await tap(page, 0.5, 0.95);
  await expect.poll(() => asked).toBeGreaterThan(0);
});

test("the program does not end while a scan runs", async ({ keep }) => {
  const data = library(BOOKS), started = Date.now();
  // The scan waits for this lock, as it does for a scan of another comieye.
  const lock = spawn("flock", [join(data, "scan.lock"), "sleep", "6"], { stdio: "ignore" });
  await new Promise((ok) => setTimeout(ok, 200));
  const s = keep(await serve(data, { idle: 3 }));
  await expect.poll(() => s.process.exitCode, { timeout: 20_000 }).toBe(0);
  expect(Date.now() - started).toBeGreaterThan(6000);
  lock.kill();
});

test("other devices need a password", async () => {
  const data = mkdtempSync(join(tmpdir(), "comieye-web-"));
  const child = spawn(program, ["serve", "--address", `${ownAddress()}:0`], { stdio: ["ignore", "ignore", "pipe"], env: { ...process.env, COMIEYE_DATA: data } });
  let text = "";
  child.stderr.on("data", (d) => { text += d; });
  expect(await new Promise((ok) => child.once("close", ok))).toBe(1);
  expect(text).toContain("comieye password");
  rmSync(data, { recursive: true });
});

test("the login form tells when the connection is not encrypted", async ({ web, page }) => {
  const notice = page.getByText("This connection is not encrypted.");
  await page.goto((await web()).url);
  await expect(notice).toBeVisible();
  await page.goto((await web(undefined, "127.0.0.1")).url);
  await expect(page.getByLabel("Password")).toBeVisible();
  await expect(notice).toBeHidden();
});
