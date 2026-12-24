// Saves screenshots of a book in three window sizes: node test/screens.ts BOOK OUT_DIR [KEYS...]
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "@playwright/test";
import { signIn, startProgram, testBook } from "./app.ts";

const [book, out, ...keys] = process.argv.slice(2);
mkdirSync(out!, { recursive: true });
const data = mkdtempSync(join(tmpdir(), "comieye-screens-"));
const s = await startProgram([testBook(book!)], data), browser = await chromium.launch();
for (const [name, width, height] of [["landscape", 1600, 900], ["portrait", 900, 1600], ["phone", 390, 844]] as const) {
  const page = await browser.newPage({ viewport: { width, height } });
  await signIn(page, s);
  await page.goto(s.url);
  await page.waitForSelector(".stage[data-pages]");
  for (const k of keys) { await page.keyboard.press(k); await page.waitForTimeout(150); }
  await page.mouse.move(width / 2, height / 2);
  await page.mouse.move(width / 2 + 5, height / 2);
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out!, `${name}.png`) });
  await page.close();
}
await browser.close();
s.process.kill();
rmSync(data, { recursive: true, force: true });
