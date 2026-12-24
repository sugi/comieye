import { spawnSync } from "node:child_process";
import { copyFileSync } from "node:fs";
import { expect, program, signIn, test, testBook } from "./app.ts";
import type { Page } from "@playwright/test";

/** The grey values drawn on screen, and how many screen pixels one row has. */
async function pixels(page: Page) {
  const [w, h, data] = await page.evaluate(() => {
    const c = document.querySelector("canvas")!, copy = new OffscreenCanvas(c.width, c.height), g = copy.getContext("2d")!;
    g.drawImage(c, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height).data;
    let text = "";
    for (let i = 0; i < d.length; i += 4) text += String.fromCharCode(d[i + 1]!);
    return [c.width, c.height, btoa(text)] as const;
  });
  return { w, h, data: Buffer.from(data, "base64") };
}

test("a book of image, text, turned and cropped pages turns page by page", async ({ read, page }) => {
  const r = await read("mixed.pdf");
  await r.expectPages(0);
  for (let i = 1; i < 10; i++) {
    await page.keyboard.press("PageDown");
    await r.expectPages(i);
  }
  await page.keyboard.press("Home");
  await r.expectPages(0);
  await page.keyboard.down("Space");
  await r.expectPages(9);
  await page.keyboard.up("Space");
});

test("image pages look exactly like the same images in a ZIP book", async ({ read, page }) => {
  const seen = [];
  for (const book of ["image.pdf", "jpeg-grey.zip"]) {
    const r = await read(book);
    await r.expectPages(0);
    await page.keyboard.press("PageDown");
    await r.expectPages(1);
    seen.push(await pixels(page));
  }
  expect([seen[0]!.w, seen[0]!.h]).toEqual([600, 880]);
  expect(seen[0]!.data.equals(seen[1]!.data)).toBe(true);
});

test("text is drawn at the size on screen, not enlarged", async ({ read, page }) => {
  await page.setViewportSize({ width: 500, height: 700 });
  const r = await read("text.pdf");
  await r.expectPages(0);
  for (const [width, height] of [[500, 700], [1400, 1900]] as const) {
    await page.setViewportSize({ width, height });
    await expect.poll(async () => (await r.box()).h).toBe(Math.min(height, Math.round(width / (600 / 880))));
    await r.expectPages(0);
    const { w, h, data } = await pixels(page);
    expect([w, h]).toEqual([(await r.box()).w, (await r.box()).h]);
    // An enlarged edge spreads over several pixels. A sharp one goes from paper to ink in one or two.
    let steep = 0;
    for (let y = Math.floor(h / 5); y < h; y++) {
      for (let x = 1; x < w; x++) {
        if (Math.abs(data[y * w + x]! - data[y * w + x - 1]!) > 180) { steep++; break; }
      }
    }
    expect(steep).toBeGreaterThan(h / 10);
  }
});

test("spreads pair the pages of a PDF", async ({ read, page }) => {
  const r = await read("mixed.pdf");
  await r.expectPages(0);
  await page.keyboard.press("s");
  // Page 7 is wider than it is tall, so it is alone.
  for (const pages of [[2, 1], [4, 3], [5], [6], [8, 7], [9]]) {
    await page.keyboard.press("PageDown");
    await r.expectPages(...pages);
  }
});

test("a broken page shows an error, and a locked book shows the reason", async ({ read, start, page }) => {
  const r = await read("broken-page.pdf");
  await r.expectPages(0);
  for (const pages of [[1], [null], [3]]) {
    await page.keyboard.press("PageDown");
    await r.expectPages(...pages);
  }
  for (const [book, reason] of [["password.pdf", "encrypted"], ["broken.pdf", "damaged PDF file"]] as const) {
    const s = await start(testBook(book));
    await signIn(page, s);
    await page.goto(s.url);
    await expect(page.locator(".notice")).toContainText(reason);
  }
});

test("the PDFium library is found, or named in the error", async ({}, info) => {
  const first = (command: string, book: string, library?: string) => {
    const env = { ...process.env, COMIEYE_PDFIUM: library };
    const { stdout, stderr } = spawnSync(command, ["page", testBook(book), "1"], { env, maxBuffer: 1 << 26 });
    return stdout.subarray(0, 2).toString("hex") + stderr;
  };
  // In `lib` of the repository, two folders above the program.
  expect(first(program, "text.pdf")).toBe("ffd8");

  const lone = info.outputPath("comieye");
  copyFileSync(program, lone);
  expect(first(lone, "text.pdf")).toContain("PDF books need libpdfium.so");
  expect(first(lone, "text.pdf", "/none/libpdfium.so")).toContain("PDF books need /none/libpdfium.so");
  expect(first(lone, "jpeg-grey.zip")).toBe("ffd8");
});
