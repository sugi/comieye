import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, ReaderPage, signIn, startProgram, test, testBook, type Started } from "./app.ts";

/** The most common bright and dark value on screen. */
const tones = (page: Page) => page.evaluate(() => {
  const canvas = document.querySelector("canvas")!, counts = new Array<number>(256).fill(0);
  const c = new OffscreenCanvas(canvas.width, canvas.height).getContext("2d")!;
  c.drawImage(canvas, 0, 0);
  const { data } = c.getImageData(0, 0, canvas.width, canvas.height);
  for (let i = 0; i < data.length; i += 4) counts[data[i]!]!++;
  const most = (from: number, to: number) => {
    let best = from;
    for (let v = from; v < to; v++) if (counts[v]! > counts[best]!) best = v;
    return best;
  };
  return { paper: most(128, 256), ink: most(0, 128) };
});
const off = (found: number, wanted: number) => Math.abs(found - wanted);

const call = async (s: Started, method: string, path: string, body?: string) => {
  const r = await fetch(new URL(`/api${path}`, s.url), { method, body: body ?? null, headers: { cookie: `comieye=${s.token}`, "content-type": "application/json" } });
  expect(r.status).toBe(200);
  return r.json();
};

for (const [book, paper, ink] of [["faded.zip", 205, 85], ["dark-paper.zip", 160, 8]] as const) {
  test(`${book} gets white paper and black ink, and its own tones without correction`, async ({ read, page }) => {
    const r = await read(book);
    for (let p = 0; p < 9; p++) {
      await r.expectPages(p);
      const t = await tones(page);
      expect(off(t.paper, 255), `paper of page ${p}`).toBeLessThanOrEqual(5);
      expect(off(t.ink, 0), `ink of page ${p}`).toBeLessThanOrEqual(5);
      await page.keyboard.press("PageDown");
    }
    await page.keyboard.press("a");
    await page.getByRole("checkbox", { name: "Adjust images" }).uncheck();
    await expect.poll(async () => off((await tones(page)).paper, paper)).toBeLessThanOrEqual(5);
    expect(off((await tones(page)).ink, ink)).toBeLessThanOrEqual(5);
    await r.expectPages(8);
    await page.getByRole("checkbox", { name: "Adjust images" }).check();
    await expect.poll(async () => off((await tones(page)).paper, 255)).toBeLessThanOrEqual(5);
  });
}

test("a colour page keeps its colours", async ({ read, page }) => {
  const r = await read("jpeg-color.cbz");
  await r.expectPages(0);
  expect(off((await tones(page)).paper, 236)).toBeLessThanOrEqual(5);
});

test("the panel changes one book, shows its own values and puts them back", async ({ page }, info) => {
  mkdirSync(info.outputDir, { recursive: true });
  writeFileSync(join(info.outputDir, "settings.toml"), "[enhance]\ntarget_white = 250\n");
  const s = await startProgram([testBook("faded.zip")], info.outputDir);
  const other = await startProgram([testBook("dark-paper.zip")], info.outputDir);
  try {
    await signIn(page, s);
    await page.goto(s.url);
    const r = new ReaderPage(page), paper = async () => (await tones(page)).paper;
    await r.expectPages(0);
    await page.keyboard.press("PageDown");
    await r.expectPages(1);
    await expect.poll(async () => off(await paper(), 250)).toBeLessThanOrEqual(3);

    await page.keyboard.press("a");
    const white = page.getByRole("slider", { name: "Paper white" }), black = page.getByRole("slider", { name: "Ink black" });
    await expect(white).toHaveValue("250");
    await expect(page.getByRole("button", { name: "Reset Paper white" })).toBeHidden();
    await expect(page.getByRole("button", { name: "Reset all" })).toBeDisabled();
    await white.fill("220");
    await black.fill("30");
    await expect.poll(async () => off(await paper(), 220)).toBeLessThanOrEqual(3);
    await expect.poll(async () => off((await tones(page)).ink, 30)).toBeLessThanOrEqual(3);
    await r.expectPages(1);
    await expect(page.locator(".adjust .own label")).toHaveText(["Paper white", "Ink black"]);

    await page.reload();
    await r.expectPages(1);
    await expect.poll(async () => off(await paper(), 220)).toBeLessThanOrEqual(3);
    await page.keyboard.press("a");
    await expect(white).toHaveValue("220");
    await page.getByRole("button", { name: "Reset Paper white" }).click();
    await expect.poll(async () => off(await paper(), 250)).toBeLessThanOrEqual(3);
    await expect(white).toHaveValue("250");
    await expect(page.locator(".adjust .own label")).toHaveText(["Ink black"]);
    await page.getByRole("button", { name: "Reset all" }).click();
    await expect(page.locator(".adjust .own")).toHaveCount(0);
    await expect.poll(async () => off((await tones(page)).ink, 0)).toBeLessThanOrEqual(3);

    const id = other.url.split("/").at(-1);
    expect((await call(other, "POST", `/books/${id}/open`)).own).toEqual({});
  } finally {
    s.process.kill("SIGKILL");
    other.process.kill("SIGKILL");
  }
});

test("a value that cannot be stored does not hold back the ones after it", async ({ startWith, signIn, page }) => {
  const s = await startWith("", testBook("jpeg-grey.zip")), settings = `/books/${s.url.split("/").at(-1)}/settings`;
  await call(s, "PUT", `${settings}/enhance.target_white`, "220");
  await call(s, "PUT", `${settings}/enhance.target_black`, "30");
  await signIn(s);
  await page.route("**/settings/enhance.target_white", (route) => route.fulfill({ status: 500, json: { error: "The disk is full" } }));
  await page.goto(s.url);
  await new ReaderPage(page).expectPages(0);
  await page.keyboard.press("a");
  await page.getByRole("button", { name: "Reset all" }).click();
  await expect(page.getByText("The disk is full")).toBeVisible();
  await expect(page.locator(".adjust .own label")).toHaveText(["Paper white"]);
  expect((await call(s, "GET", settings)).own).toEqual({ "enhance.target_white": 220 });
});

test("resetting all values includes one that is being stored", async ({ startWith, signIn, page }) => {
  const s = await startWith("", testBook("jpeg-grey.zip")), settings = `/books/${s.url.split("/").at(-1)}/settings`;
  await call(s, "PUT", `${settings}/enhance.target_white`, "220");
  await signIn(s);
  let release = () => {};
  const released = new Promise<void>((ok) => { release = ok; });
  await page.route("**/settings/enhance.gamma", async (route) => { await released; await route.continue(); });
  await page.goto(s.url);
  await new ReaderPage(page).expectPages(0);
  await page.keyboard.press("a");
  const stored = page.waitForRequest("**/settings/enhance.gamma");
  await page.getByRole("slider", { name: "Gamma" }).fill("1.5");
  await stored;
  await page.getByRole("button", { name: "Reset all" }).click();
  release();
  await expect(page.locator(".adjust .own")).toHaveCount(0);
  await expect(page.getByRole("slider", { name: "Gamma" })).toHaveValue("1");
});

test("the last adjustment is stored when the reader is left at once", async ({ startWith, signIn, page }) => {
  const s = await startWith("", testBook("jpeg-grey.zip"));
  await signIn(s);
  await page.goto(s.url);
  await new ReaderPage(page).expectPages(0);
  await page.keyboard.press("a");
  await page.getByRole("slider", { name: "Gamma" }).fill("1.5");
  await page.keyboard.press("Escape");
  await expect(page.locator(".adjust")).toHaveCount(0);
  await expect.poll(async () => (await call(s, "GET", `/books/${s.url.split("/").at(-1)}/settings`)).own).toEqual({ "enhance.gamma": 1.5 });
});

test("dragging a slider prepares the pages once, and keys turn pages again afterwards", async ({ read, page }) => {
  await page.setViewportSize({ width: 700, height: 500 });
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("f");
  await expect.poll(async () => (await r.box()).h).toBe(880);
  await page.keyboard.press("ArrowDown");
  const { y } = await r.box();
  expect(y).toBeLessThan(0);

  await page.keyboard.press("a");
  const slider = page.getByRole("slider", { name: "Gamma" }), box = (await slider.boundingBox())!;
  const streams: string[] = [], changes: string[] = [];
  page.on("request", (q) => {
    if (q.url().includes("/stream?")) streams.push(q.url());
    if (q.url().includes("/settings/")) changes.push(q.postData()!);
  });
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  for (let i = 1; i <= 20; i++) await page.mouse.move(box.x + box.width / 2 + i * 2, box.y + box.height / 2);
  await page.mouse.up();
  await expect.poll(() => [streams.length, changes.length]).toEqual([1, 1]);
  await expect(slider).toHaveValue(changes[0]!);
  await r.expectPages(0);
  expect((await r.box()).y).toBe(y);
  await page.keyboard.press("ArrowLeft");
  await r.expectPages(1);
  expect(changes).toHaveLength(1);
});

test("a slider reached with the Tab key moves with the arrow keys", async ({ read, page }) => {
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("a");
  const slider = page.getByRole("slider", { name: "Contrast" }), before = Number(await slider.inputValue());
  await slider.focus();
  await page.keyboard.press("ArrowRight");
  expect(Number(await slider.inputValue())).toBeCloseTo(before + 0.05, 2);
  await expect(page.locator(".adjust .own label")).toHaveText(["Contrast"]);
  await r.expectPages(0);
});

test("levels are stored at the first opening and later openings use them", async ({ page }, info) => {
  const stored = () => execFileSync("sqlite3", [join(info.outputDir, "library.db"), "SELECT data FROM levels"], { encoding: "utf8" }).trim();
  mkdirSync(info.outputDir, { recursive: true });
  for (const expected of [255, 128]) {
    const s = await startProgram([testBook("faded.zip")], info.outputDir);
    try {
      await signIn(page, s);
      await page.goto(s.url);
      await new ReaderPage(page).expectPages(0);
      // Without page_adapt only the stored values count.
      await call(s, "PUT", `/books/${s.url.split("/").at(-1)}/settings/enhance.page_adapt`, "0");
      await page.reload();
      await new ReaderPage(page).expectPages(0);
      await expect.poll(stored).toContain("white");
      await expect.poll(async () => off((await tones(page)).paper, expected)).toBeLessThanOrEqual(5);
    } finally {
      s.process.kill("SIGKILL");
    }
    // Values that no measurement of this book would give.
    const wrong = JSON.stringify([{ color: false, levels: { black: 0, white: 408 } }]);
    execFileSync("sqlite3", [join(info.outputDir, "library.db"), `UPDATE levels SET data = '${wrong}'`]);
  }
});

test("in a narrow window the panel does not cover the button that closes it", async ({ read, page }) => {
  await page.setViewportSize({ width: 390, height: 600 });
  const r = await read("jpeg-grey.zip");
  await r.expectPages(0);
  await page.keyboard.press("a");
  await expect(page.locator(".adjust")).toBeVisible();
  await page.getByRole("button", { name: "Reset all" }).scrollIntoViewIfNeeded();
  await page.getByRole("button", { name: "Image adjustments", exact: true }).click({ timeout: 3000 });
  await expect(page.locator(".adjust")).toBeHidden();
});
