import { expect, ReaderPage, signIn, startProgram, test, testBook } from "./app.ts";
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

  const slider = page.getByLabel("Page");
  await page.mouse.move(300, 300);
  await slider.fill("150");
  await r.expectPages(149);
  await page.keyboard.down("PageUp");
  await r.expectPages(0);
  await page.keyboard.up("PageUp");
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
  await r.expectPages(3, 2);
  await page.keyboard.press("d");
  await r.expectPages(2, 3);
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
  await page.keyboard.press("f");
  await expect.poll(size).toEqual([600, 880]);
  await page.keyboard.press("u");
  await expect.poll(size).toEqual([1000, 1467]);
  await page.keyboard.press("f");
  await expect.poll(size).toEqual([341, 500]);
  await page.keyboard.press("f");
  await expect.poll(size).toEqual([600, 880]);
  await page.setViewportSize({ width: 1000, height: 1100 });
  await page.keyboard.press("f");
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
  await page.keyboard.press("f");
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
  await page.keyboard.press("f");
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
    for (let i = 0; i < 3; i++) await page.keyboard.press("f");
    await expect(page.locator(".toolbar")).toContainText("Original size");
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

const isRunning = (pid: number) => { try { process.kill(pid, 0); return true; } catch { return false; } };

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
  const pid = Number(await new Promise((ok) => parent.stdout.once("data", (d) => ok(String(d)))));
  expect(isRunning(pid)).toBe(true);
  parent.kill("SIGKILL");
  await expect.poll(() => isRunning(pid), { timeout: 5000 }).toBe(false);
});
