// Time to prepare every page of a book for a browser on another device, with a limited network if asked for.
//   COMIEYE_BIN=../target/release/comieye node test/web-speed.ts BOOK [--mbit 50] [--size 3840x2160] [--hold] [--loopback]
// Prints the time, the size and quality that pages were asked for with, and how many turns each lasted.
import { cpSync, rmSync } from "node:fs";
import { basename, join } from "node:path";
import { parseArgs } from "node:util";
import { chromium } from "@playwright/test";
import { library, limitNetwork, logIn, serve } from "./web.ts";

const { values: o, positionals: [book] } = parseArgs({ allowPositionals: true, options: {
  mbit: { type: "string" }, size: { type: "string", default: "3840x2160" }, hold: { type: "boolean" }, loopback: { type: "boolean" } } });
const [width, height] = o.size.split("x").map(Number) as [number, number];
const data = library({});
cpSync(book!, join(data, "books", basename(book!)));
const s = await serve(data, o.loopback ? { host: "127.0.0.1" } : {}), browser = await chromium.launch();
try {
  const page = await browser.newPage({ viewport: { width, height } });
  await logIn(page, s);
  await page.locator(".tile[id]").first().waitFor();
  if (o.mbit) await limitNetwork(page, Number(o.mbit));
  const started: { at: number; quality: string }[] = [];
  let bytes = 0;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Network.enable");
  cdp.on("Network.dataReceived", (e) => { bytes += e.dataLength; });
  page.on("request", (q) => {
    const p = new URL(q.url()).searchParams;
    if (p.has("unit")) started.push({ at: Number(p.get("unit")), quality: `${p.get("scale") ?? 1}/${p.get("quality") ?? 90}` });
  });
  await page.locator(".tile[id]").first().click();
  await page.waitForFunction(() => (globalThis as any).comieyeBench.units && (globalThis as any).comieyeBench.shown.length);
  let ms: number;
  if (o.hold) {
    await page.keyboard.down("Space");
    ms = await page.waitForFunction(() => {
      const b = (globalThis as any).comieyeBench, t = b.shown.map((x: number[]) => x[1]);
      return b.shown.at(-1)[0] === b.units.length - 1 && t.at(-1) - t[2];
    }, null, { timeout: 300_000 }).then((h) => h.jsonValue()) as number;
    await page.keyboard.up("Space");
  } else ms = await page.evaluate(() => (globalThis as any).comieyeBench.prepareAll());
  console.log(JSON.stringify({ ...o, total_ms: Math.round(ms), mb: Math.round(bytes / 1e6), streams: started.map((x) => `${x.at}: ${x.quality}`) }));
} finally {
  await browser.close();
  s.process.kill();
  rmSync(data, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
