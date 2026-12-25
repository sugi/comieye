import { authorize, expect, isRunning, ReaderPage, signIn, startProgram, test, testBook } from "./app.ts";
import { spawn } from "node:child_process";

test("arrow keys follow the reading direction", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("ArrowLeft");
  await r.expectPages(1);
  await page.keyboard.press("ArrowRight");
  await r.expectPages(0);
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("d");
  await page.keyboard.press("ArrowRight");
  await r.expectPages(1);
  await page.keyboard.press("End");
  await r.expectPages(8);
  await page.keyboard.press("PageDown");
  await page.keyboard.press("PageUp");
  await r.expectPages(7);
  await page.keyboard.press("Home");
  await r.expectPages(0);
});

test("a held key shows every page in order, then a jump and going back work", async ({ read, page }) => {
  const r = await read("long.zip");
  await r.expectPages(0);
  await page.keyboard.down("Space");
  await r.expectPages(199);
  await page.keyboard.up("Space");
  const order = await page.evaluate(() => (globalThis as any).comieyeBench.shown.map((s: number[]) => s[0]));
  expect(order).toEqual(Array.from({ length: 200 }, (_, i) => i));

  const slider = page.getByLabel("Page", { exact: true });
  await page.mouse.move(300, 300);
  await slider.fill("150");
  await r.expectPages(149);
  await page.keyboard.down("PageUp");
  await r.expectPages(0);
  await page.keyboard.up("PageUp");
});

test("holding Space or Shift+Space turns pages also when the press only scrolled", async ({ read, page }) => {
  await page.setViewportSize({ width: 600, height: 500 });
  const r = await read("jpeg-grey.zip", '[view]\nfit = "width"'), y = async () => (await r.box()).y;
  await r.expectPages(0);
  for (let i = 0; i < 2; i++) await page.keyboard.press("PageDown");
  await r.expectPages(2);
  await page.keyboard.press("Space");
  await expect.poll(y).toBe(-380);
  await page.keyboard.down("Shift");
  await page.keyboard.down("Space");
  await r.expectPages(0);
  await page.keyboard.up("Space");
  await page.keyboard.up("Shift");

  for (let i = 0; i < 3; i++) await page.keyboard.press("PageDown");
  await r.expectPages(3);
  await page.keyboard.press("PageUp");
  await r.expectPages(2);
  expect(await y()).toBe(0);
  await page.keyboard.down("Space");
  await r.expectPages(8);
  await page.keyboard.up("Space");
});

test("a held key keeps turning back when the pages are prepared again meanwhile", async ({ read, page }) => {
  const r = await read("long.zip");
  await r.expectPages(0);
  await page.keyboard.press("End");
  await r.expectPages(199);
  await page.keyboard.down("PageUp");
  await expect.poll(async () => (await r.drawn())[0]).toBeLessThan(180);
  await page.keyboard.press("w");
  await r.expectPages(0);
});

test("the key repeat of the system does not turn pages", async ({ read, page }) => {
  const r = await read("long.zip", "[reading]\npages_per_second = 2");
  await r.expectPages(0);
  // Playwright sends every further `down` as a repeat.
  for (const end = Date.now() + 1200; Date.now() < end;) await page.keyboard.down("Space");
  await page.keyboard.up("Space");
  const turns = await r.turns(), last = turns.at(-1)!;
  // The press, the start of the hold, and two more in each second. One more may be made up for.
  expect(last.unit).toBeGreaterThan(1);
  expect(last.unit).toBeLessThanOrEqual(3 + 2 * (last.at - turns[1]!.at) / 1000);
});

test("pages_per_second sets the pace of a held key", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip", "[reading]\npages_per_second = 5");
  await r.expectPages(0);
  await page.keyboard.down("Space");
  await r.expectPages(8);
  await page.keyboard.up("Space");
  const t = (await r.turns()).map((s) => s.at);
  // The first turn is the press, and the pace starts at the second. Then come 6 pages of 200 ms, and a busy computer
  // can only take away what the pace makes up for. At 50 pages per second it would be 120 ms.
  expect(t.at(-1)! - t[2]!).toBeGreaterThan(850);
});

test("keys pressed faster than pages load all count", async ({ read, page }) => {
  const r = await read("long.zip");
  await r.expectPages(0);
  await page.route("**/stream?*", async (route) => { await new Promise((ok) => setTimeout(ok, 300)); await route.continue(); });
  await page.keyboard.press("End");
  for (let i = 0; i < 20; i++) await page.keyboard.press("PageUp");
  await r.expectPages(179);
});

test("spreads pair pages, keep the current page and can be shifted", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("s");
  await r.expectPages(0);
  await page.keyboard.press("Space");
  await r.expectPages(2, 1);
  await page.keyboard.press("Space");
  await r.expectPages(4, 3);
  await page.keyboard.press("s");
  await r.expectPages(3);
  await page.keyboard.press("PageDown");
  await r.expectPages(4);
  await page.keyboard.press("s");
  await r.expectPages(4, 3);
  await page.keyboard.press("x");
  await r.expectPages(5, 4);
  await page.keyboard.press("d");
  await r.expectPages(4, 5);
  await page.keyboard.press("End");
  await r.expectPages(8);
});

test("a wide page is alone in spread mode", async ({ read, page }) => {
  const r = await read("wide-page.zip");
  await r.expectPages(0);
  await page.keyboard.press("s");
  for (const pages of [[2, 1], [3], [4], [6, 5], [8, 7], [9]]) {
    await page.keyboard.press("PageDown");
    await r.expectPages(...pages);
  }
});

test("fit modes and enlarging give the described size", async ({ read, page }) => {
  await page.setViewportSize({ width: 1000, height: 500 });
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  const size = async () => { const { w, h } = await r.box(); return [w, h]; };
  await expect.poll(size).toEqual([341, 500]);
  await page.keyboard.press("w");
  await expect.poll(size).toEqual([600, 880]);
  await page.keyboard.press("u");
  await expect.poll(size).toEqual([1000, 1467]);
  await page.keyboard.press("h");
  await expect.poll(size).toEqual([341, 500]);
  await page.keyboard.press("n");
  await expect.poll(size).toEqual([600, 880]);
  await page.setViewportSize({ width: 1000, height: 1100 });
  await page.keyboard.press("b");
  await expect.poll(size).toEqual([750, 1100]);
  await page.keyboard.press("s");
  await page.keyboard.press("PageDown");
  await expect.poll(size).toEqual([1000, 733]);
  await page.keyboard.press("u");
  await page.setViewportSize({ width: 1600, height: 1100 });
  await expect.poll(size).toEqual([1200, 880]);
});

test("Space scrolls a page larger than the window before it turns", async ({ read, page }) => {
  await page.setViewportSize({ width: 600, height: 500 });
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("w");
  await expect.poll(async () => (await r.box()).h).toBe(880);
  expect((await r.box()).y).toBe(0);
  await page.keyboard.press("Space");
  expect((await r.box()).y).toBe(-380);
  await r.expectPages(0);
  await page.keyboard.press("Space");
  await r.expectPages(1);
  expect((await r.box()).y).toBe(0);
  await page.keyboard.press("Shift+Space");
  await r.expectPages(0);
  expect((await r.box()).y).toBe(-380);
  await page.keyboard.down("Space");
  await r.expectPages(8);
  await page.keyboard.up("Space");
});

test("the wheel scrolls, then turns", async ({ read, page }) => {
  await page.setViewportSize({ width: 600, height: 500 });
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.mouse.move(300, 250);
  await page.mouse.wheel(0, 120);
  await r.expectPages(1);
  await page.keyboard.press("w");
  await expect.poll(async () => (await r.box()).h).toBe(880);
  await page.mouse.wheel(0, 300);
  await expect.poll(async () => (await r.box()).y).toBe(-300);
  await page.mouse.wheel(0, 300);
  await expect.poll(async () => (await r.box()).y).toBe(-380);
  await page.mouse.wheel(0, 120);
  await r.expectPages(2);
  await page.mouse.wheel(0, -120);
  await r.expectPages(1);
  expect((await r.box()).y).toBe(-380);
});

test("resizing prepares pages again and keeps the current page", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("s");
  for (let i = 0; i < 2; i++) await page.keyboard.press("PageDown");
  await r.expectPages(4, 3);
  await page.setViewportSize({ width: 500, height: 900 });
  await expect.poll(async () => (await r.box()).w).toBe(500);
  await r.expectPages(4, 3);
  await page.setViewportSize({ width: 900, height: 400 });
  await expect.poll(async () => (await r.box()).h).toBe(400);
  await r.expectPages(4, 3);
});

test("resizing keeps the place on a page larger than the window", async ({ read, page }) => {
  await page.setViewportSize({ width: 600, height: 500 });
  const r = await read("jpeg-grey.zip", '[view]\nfit = "width"');
  await r.expectPages(0);
  await page.keyboard.press("PageDown");
  await r.expectPages(1);
  const y = async () => (await r.box()).y;
  await page.mouse.move(300, 250);
  await page.mouse.wheel(0, 95);
  await expect.poll(y).toBe(-95);
  // A quarter of the way down, of the 880 - 700 pixels that do not fit now.
  await page.setViewportSize({ width: 600, height: 700 });
  await expect.poll(y).toBe(-45);
  // Several sizes in a row, as when a window grows to full screen. The page is 440 pixels high in the last one.
  for (const [width, height] of [[450, 700], [300, 880], [300, 300]] as const) await page.setViewportSize({ width, height });
  await expect.poll(async () => { const b = await r.box(); return [b.h, b.y]; }).toEqual([440, -35]);
  await page.keyboard.press("Space");
  await expect.poll(y).toBe(-140);
  await page.setViewportSize({ width: 600, height: 500 });
  await expect.poll(y).toBe(-380);
  await r.expectPages(1);
  await page.keyboard.press("Space");
  await r.expectPages(2);
  expect(await y()).toBe(0);
});

test("letter keys work with Caps Lock on", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("PageDown");
  await r.expectPages(1);
  // Playwright sends a capital letter without the Shift key.
  await page.keyboard.press("S");
  await r.expectPages(2, 1);
  await page.keyboard.press("D");
  await r.expectPages(1, 2);
  await page.keyboard.press("A");
  await expect(page.getByRole("button", { name: "Image adjustments" })).toHaveAttribute("aria-pressed", "true");
});

test("a rotated page stays rotated until the book is closed", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("ArrowLeft");
  await r.expectPages(1);
  const upright = await r.box(), shape = async () => { const { w, h } = await r.box(); return w > h ? "wide" : "tall"; };
  expect(upright.h).toBeGreaterThan(upright.w);
  // The number of a rotated page cannot be read.
  await page.evaluate(() => { (globalThis as any).comieyeBench.check = false; });
  await page.keyboard.press("r");
  await expect.poll(shape).toBe("wide");
  await page.keyboard.press("ArrowLeft");
  await r.expectPages(2);
  expect(await shape()).toBe("tall");
  await page.keyboard.press("ArrowRight");
  await expect.poll(shape).toBe("wide");
  for (let i = 0; i < 3; i++) await page.keyboard.press("r");
  await r.expectPages(1);
  expect(await r.box()).toEqual(upright);
  await page.keyboard.press("r");
  await expect.poll(shape).toBe("wide");
  await page.reload();
  await r.expectPages(1);
  expect(await r.box()).toEqual(upright);
});

test("closed books do not stay in memory, and leave nothing running", async ({ start, page }) => {
  const s = await start(testBook("jpeg-grey.zip")), errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  // Without the notes for `ReaderPage`, which would keep the first book.
  await authorize(page, s);
  await page.goto(s.url);
  for (let i = 0; i < 3; i++) {
    await expect(page.locator(".stage[data-pages]")).toBeVisible();
    await page.mouse.move(300, 300 + i);
    await page.keyboard.press("PageDown");
    await page.keyboard.press("a");
    await expect(page.locator(".panel:visible")).toHaveCount(1);
    await page.evaluate(() => {
      ((globalThis as any).canvases ??= []).push(new WeakRef(document.querySelector("canvas")!));
      location.hash = "#/";
    });
    await expect(page.getByRole("listbox", { name: "Books" })).toBeVisible();
    if (i < 2) await page.goBack();
  }
  await expect.poll(async () => {
    await page.requestGC();
    return page.evaluate(() => (globalThis as any).canvases.filter((c: WeakRef<object>) => c.deref()).length);
  }).toBe(0);
  // The toolbar would hide by itself after 2 s.
  await page.waitForTimeout(2500);
  expect(errors).toEqual([]);
});

test("a broken page shows an error in its place", async ({ read, page }) => {
  const r = await read("broken-page.zip");
  await r.expectPages(0);
  await page.keyboard.press("s");
  await page.keyboard.press("PageDown");
  await r.expectPages(null, 1);
  await expect(page.locator(".broken")).toContainText("this is not an image");
  await page.keyboard.press("PageDown");
  await r.expectPages(4, 3);
  await expect(page.locator(".broken")).toHaveCount(0);
});

// Emulated scaling reports sizes differently from a scaled desktop, so the browser is started with the scale.
for (const scale of [1, 1.1, 1.5]) {
  test(`original size shows one image pixel per screen pixel at ${scale * 100 | 0}% scale`, async ({ start, playwright }) => {
    const browser = await playwright.chromium.launch({
      args: [`--force-device-scale-factor=${scale}`, "--window-size=1300,1000"],
    });
    const page = await browser.newPage({ viewport: null });
    const s = await start(testBook("pixel-pattern.zip"));
    await signIn(page, s);
    await page.goto(s.url);
    const r = new ReaderPage(page);
    await r.expectPages(0);
    await page.keyboard.press("n");
    await expect(page.locator(".bar").getByLabel("Size on screen")).toHaveValue("original");
    await page.keyboard.press("End");
    await expect.poll(async () => (await r.box()).w).toBe(1000);
    const [ratio, width] = await page.evaluate(() => [devicePixelRatio, innerWidth] as const);
    expect(ratio).toBeCloseTo(scale, 2);
    expect(Math.abs((await r.box()).x - (width * ratio - 1000) / 2)).toBeLessThan(2);
    const shot = (await page.screenshot({ scale: "device" })).toString("base64");
    const row = await page.evaluate(async (data) => {
      const b = await createImageBitmap(new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))]));
      const c = new OffscreenCanvas(b.width, b.height), g = c.getContext("2d")!;
      g.drawImage(b, 0, 0);
      return [...g.getImageData(b.width / 2 - 100, 100, 200, 1).data].filter((_, i) => i % 4 === 0);
    }, shot);
    expect([row.filter((v) => v < 60).length, row.filter((v) => v > 195).length]).toEqual([100, 100]);
    await browser.close();
  });
}

test("a file that is not a book shows the reason", async ({ start, page }) => {
  const s = await start(testBook("not-a-zip.zip"));
  await signIn(page, s);
  await page.goto(s.url);
  await expect(page.locator(".notice")).toContainText("not a book");
});

test("the program ends when its pipe closes", async ({}, info) => {
  const s = await startProgram([testBook("jpeg-grey.zip")], info.outputDir);
  expect(isRunning(s.process.pid!)).toBe(true);
  s.process.stdin!.end();
  await expect.poll(() => s.process.exitCode, { timeout: 5000 }).toBe(0);
});

test("the program ends when its parent is killed", async ({}, info) => {
  const code = `const c = require("child_process").spawn(${JSON.stringify(process.cwd() + "/../target/debug/comieye")},
    ["app"], { stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, COMIEYE_DATA: ${JSON.stringify(info.outputDir)} } });
    c.stdout.once("data", () => process.stdout.write(String(c.pid))); setInterval(() => {}, 1000);`;
  const parent = spawn(process.execPath, ["-e", code], { stdio: ["ignore", "pipe", "inherit"] });
  let pid = 0;
  try {
    pid = Number(await new Promise((ok) => parent.stdout.once("data", (d) => ok(String(d)))));
    expect(isRunning(pid)).toBe(true);
  } finally {
    parent.kill("SIGKILL");
  }
  await expect.poll(() => isRunning(pid), { timeout: 5000 }).toBe(false);
});

test("the size on screen is chosen from a list, which leaves the keys to the reader", async ({ read, page }) => {
  await page.setViewportSize({ width: 1000, height: 500 });
  const r = await read("jpeg-grey.zip"), list = page.locator(".bar").getByLabel("Size on screen");
  await r.expectPages(0);
  const height = async () => (await r.box()).h;
  await page.mouse.move(300, 300);
  await page.mouse.move(310, 300);
  await expect(list).toHaveValue("both");
  await expect(list).toHaveAttribute("title", "Whole page (B)\nFit width (W)\nFit height (H)\nOriginal size (N)");
  await list.selectOption("Fit width");
  await expect.poll(height).toBe(880);
  await page.keyboard.press("PageDown");
  await r.expectPages(1);
  await page.keyboard.press("b");
  await expect.poll(height).toBe(500);
  await expect(list).toHaveValue("both");

  // Longer than the toolbar stays without the mouse.
  await list.click();
  await page.mouse.move(310, 310);
  await page.waitForTimeout(2500);
  expect(await list.evaluate((e) => e.matches(":open"))).toBe(true);
  await expect(list).toBeVisible();
  await page.keyboard.press("Escape");
  await expect.poll(() => list.evaluate((e) => e.matches(":open"))).toBe(false);
  await r.expectPages(1);
  await page.keyboard.press("PageDown");
  await r.expectPages(2);
  await page.keyboard.press("w");
  await expect.poll(height).toBe(880);
});

test("full screen is switched with the button and F11, and ends before the reader does", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip"), isFull = () => page.evaluate(() => !!document.fullscreenElement);
  await r.expectPages(0);
  expect(await isFull()).toBe(false);
  const button = page.getByRole("button", { name: "Full screen" });
  await page.mouse.move(300, 300);
  await page.mouse.move(310, 300);
  await button.click();
  await expect.poll(isFull).toBe(true);
  await expect(button).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("f");
  await expect.poll(isFull).toBe(false);
  await page.keyboard.press("F11");
  await expect.poll(isFull).toBe(true);
  await page.keyboard.press("PageDown");
  await r.expectPages(1);
  await page.keyboard.press("Escape");
  await expect.poll(isFull).toBe(false);
  await r.expectPages(1);
  await page.keyboard.press("F11");
  await expect.poll(isFull).toBe(true);
  await page.mouse.move(300, 320);
  await page.getByRole("button", { name: "Library" }).click();
  await expect(page.locator(".reader")).toHaveCount(0);
  await expect.poll(isFull).toBe(false);
});
