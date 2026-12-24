import { spawn } from "node:child_process";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, loadavg, tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { parseArgs } from "node:util";
import { connect } from "./cdp.js";
import { usage } from "./proc.js";

const VIEWS = { landscape: [3840, 2160], portrait: [2160, 3840] };
const CASES = {
  prepare: "read and decode every page with no pacing and no drawing",
  hold: "hold Space from the first page to the last",
  check: "hold Space and compare the page number drawn in each image with the expected page",
  click: "click a known book in the library and wait until its first page is drawn",
};
const HELP = `bench/run CASE [options]

Cases:
${Object.entries(CASES).map(([k, v]) => `  ${k.padEnd(9)}${v}`).join("\n")}

Options:
  --book FILE       default testbooks/out/bench/standard.zip. large.zip has 2400x3467 pages
  --view NAME       landscape (3840x2160) or portrait (2160x3840). Headless only. Default landscape
  --spread          two-page spreads
  --fit MODE        both, width, height or original. Default: as in the settings
  --enlarge         enlarge pages that are smaller than the window
  --runs N          default 5. The median is reported with the range
  --electron        real full-screen window on the desktop, instead of headless Chromium
  --server CMD      start this instead of comieye. It gets the book as its last argument and prints a URL
  --label TEXT      stored with the result
  --out FILE        append one JSON line per run. Default bench/out/results.jsonl

Runs refuse to start while the one-minute load average is above 3. Limits are in the design spec.`;

const { values: o, positionals: [kase] } = parseArgs({
  allowPositionals: true,
  options: {
    help: { type: "boolean" }, book: { type: "string", default: "testbooks/out/bench/standard.zip" },
    view: { type: "string", default: "landscape" }, spread: { type: "boolean", default: false },
    fit: { type: "string" }, enlarge: { type: "boolean", default: false },
    runs: { type: "string", default: "5" }, electron: { type: "boolean", default: false },
    server: { type: "string" }, label: { type: "string", default: "" },
    out: { type: "string", default: "bench/out/results.jsonl" },
  },
});
if (o.help || !CASES[kase] || !VIEWS[o.view] || !["both", "width", "height", "original"].includes(o.fit ?? "both")) {
  console.log(HELP);
  process.exit(o.help ? 0 : 2);
}

const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const round = (v) => Math.round(v * 10) / 10;

function chromium() {
  if (process.env.COMIEYE_CHROMIUM) return process.env.COMIEYE_CHROMIUM;
  const root = join(homedir(), ".cache/ms-playwright");
  const { revision } = JSON.parse(readFileSync("ui/node_modules/playwright-core/browsers.json", "utf8"))
    .browsers.find((b) => b.name === "chromium-headless-shell");
  const path = join(root, `chromium_headless_shell-${revision}/chrome-headless-shell-linux64/chrome-headless-shell`);
  if (!existsSync(path)) throw new Error(`${path} is missing. Run: cd ui && npx playwright install chromium`);
  return path;
}

const firstLine = (stream) => new Promise((ok, ng) => {
  const lines = createInterface({ input: stream });
  lines.once("line", ok);
  lines.once("close", () => ng(new Error("the program ended without printing its address")));
});

const devtoolsPort = (stderr) => new Promise((ok, ng) => {
  const lines = createInterface({ input: stderr });
  lines.on("line", (l) => { const m = l.match(/DevTools listening on ws:\/\/[^:]+:(\d+)/); if (m) ok(+m[1]); });
  lines.once("close", () => ng(new Error("the browser ended before it was ready")));
});

const injected = `${readFileSync("bench/page.js", "utf8")};comieyeBench.check = ${kase === "check"};`;

const children = [];
const stop = () => { for (const c of children.splice(0)) try { process.kill(-c.pid, "SIGKILL"); } catch {} };
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => { stop(); process.exit(1); });

async function once() {
  const temp = mkdtempSync(join(tmpdir(), "comieye-bench-"));
  try {
    if (kase === "click") {
      mkdirSync(join(temp, "data/books"), { recursive: true });
      copyFileSync(o.book, join(temp, "data/books/book.zip"));
      writeFileSync(join(temp, "data/settings.toml"), `[library]\nroots = [${JSON.stringify(join(temp, "data/books"))}]\n`);
      // The first opening stores what comieye learns about the book.
      await launch(temp);
    }
    return await launch(temp);
  } finally {
    rmSync(temp, { recursive: true, force: true, maxRetries: 5 });
  }
}

async function launch(temp) {
  const books = kase === "click" ? [] : [o.book];
  const env = { ...process.env, COMIEYE_DATA: join(temp, "data") };
  const start = (cmd, args, stdio) => {
    const c = spawn(cmd, args, { stdio, env, detached: true });
    c.on("error", (e) => console.error(String(e)));
    children.push(c);
    return c;
  };
  let page;
  try {
    const query = String(new URLSearchParams({ ...(o.spread && { spread: 1 }), ...(o.fit && { fit: o.fit }), ...(o.enlarge && { enlarge: 1 }) }));
    if (o.electron) {
      env.XDG_RUNTIME_DIR ??= "/run/user/1000";
      const e = start("electron/node_modules/electron/dist/electron",
        ["--ozone-platform=wayland", "--fullscreen", "--remote-debugging-port=0", "electron", ...books], ["ignore", "inherit", "pipe"]);
      page = await connect(await devtoolsPort(e.stderr), (u) => u.startsWith("http"));
      await page.send("Page.enable");
      await page.send("Page.addScriptToEvaluateOnNewDocument", { source: injected });
      const url = new URL(await page.evaluate("location.href"));
      if (query) url.search = query;
      await page.send("Page.navigate", { url: "about:blank" });
      await page.send("Page.navigate", { url: url.href });
    } else {
      const [cmd, ...args] = o.server ? o.server.split(" ") : ["target/release/comieye", "app"];
      const line = await firstLine(start(cmd, [...args, ...books], ["pipe", "pipe", "inherit"]).stdout);
      const { url, token } = line.startsWith("{") ? JSON.parse(line) : { url: line };
      const [w, h] = VIEWS[o.view];
      const b = start(chromium(), ["--remote-debugging-port=0", `--user-data-dir=${temp}/profile`, "--no-first-run",
        `--window-size=${w},${h}`, "about:blank"], ["ignore", "ignore", "pipe"]);
      page = await connect(await devtoolsPort(b.stderr));
      await page.send("Page.enable");
      if (token) await page.send("Network.setCookie", { name: "comieye", value: token, url, httpOnly: true });
      await page.send("Emulation.setDeviceMetricsOverride", { width: w, height: h, deviceScaleFactor: 1, mobile: false });
      await page.send("Page.addScriptToEvaluateOnNewDocument", { source: injected });
      const target = new URL(url);
      if (query) target.search = query;
      await page.send("Page.navigate", { url: target.href });
    }
    const roots = children.map((c) => c.pid);
    const result = { case: kase, label: o.label, book: o.book, spread: o.spread, ...(o.fit && { fit: o.fit }), ...(o.enlarge && { enlarge: true }),
      view: await page.evaluate("Math.round(innerWidth*devicePixelRatio)+'x'+Math.round(innerHeight*devicePixelRatio)"),
      host: o.electron ? "electron" : "headless" };
    const wait = async (what, expression, ms = 60000) => {
      for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) if (await page.evaluate(expression)) return;
      throw new Error(`waited ${ms / 1000} s for ${what}`);
    };
    const drawn = await page.evaluate("new Promise((ok) => { const n = comieyeBench.ticks.length; setTimeout(() => ok(comieyeBench.ticks.length - n), 1000); })");
    if (drawn < 20) throw new Error("INCONCLUSIVE: the window is not being drawn. The screen is probably locked or asleep");
    if (kase === "prepare") {
      const cpu = usage(roots).cpu;
      result.total_ms = round(await page.evaluate("comieyeBench.prepareAll()"));
      const u = usage(roots);
      return { ...result, cpu_s: round(u.cpu - cpu), mem_mb: round(u.memory) };
    }
    if (kase === "click") {
      const tile = `document.querySelector(".tile img")`;
      await wait("the book in the list", `${tile}?.complete`);
      await sleep(1500);
      const [x, y] = await page.evaluate(`(() => { const r = ${tile}.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
      await page.evaluate(`addEventListener("click", (e) => { comieyeBench.clicked = e.timeStamp; }, { capture: true, once: true }); 0`);
      for (const type of ["mousePressed", "mouseReleased"]) await page.send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
      // The page is on screen when the frame after the one that drew it begins.
      const drawn = "comieyeBench.ticks.filter((t) => t > comieyeBench.shown[0]?.[1])[1]";
      await wait("the first page", drawn);
      const total = round(await page.evaluate(`${drawn} - comieyeBench.clicked`));
      await sleep(500);
      return { ...result, total_ms: total };
    }
    await wait("the first page", "comieyeBench.units && comieyeBench.shown.length > 0");
    if (o.electron) await sleep(1500);
    // A window that is still growing to full screen shows the first page more than once.
    await page.evaluate("comieyeBench.ticks.length = 0; comieyeBench.shown.splice(0, comieyeBench.shown.length - 1); 0");
    const cpu = usage(roots).cpu;
    const key = { key: " ", code: "Space", windowsVirtualKeyCode: 32, text: " " };
    await page.send("Input.dispatchKeyEvent", { type: "keyDown", ...key });
    await wait("the last page", "comieyeBench.shown.at(-1)?.[0] === comieyeBench.units.length - 1");
    const u = usage(roots);
    await page.send("Input.dispatchKeyEvent", { type: "keyUp", ...key });
    const { shown, ticks, units, wrong } = await page.evaluate(
      "({ shown: comieyeBench.shown, ticks: comieyeBench.ticks, units: comieyeBench.units.length, wrong: comieyeBench.wrong })");
    const order = shown.map((s) => s[0]);
    if (order.length !== units || order.some((n, i) => n !== i)) throw new Error(`turns out of order: ${order}`);
    if (kase === "check") {
      const pages = shown.reduce((a, s) => a + s[2], 0);
      if (wrong.length) throw new Error(`${wrong.length} of ${pages} pages are wrong: ${JSON.stringify(wrong.slice(0, 5))}`);
      return { ...result, correct: pages };
    }
    // The first press turns one page, and continuous turning starts 300 ms later. That pause is not a late page.
    const t = shown.slice(1).map((s) => s[1]), gaps = t.slice(2).map((v, i) => v - t[i + 1]);
    const frames = ticks.slice(1).map((v, i) => v - ticks[i]).sort((a, b) => a - b);
    return { ...result, total_ms: round(t.at(-1) - t[1]), from_press_ms: round(t.at(-1) - t[0]), longest_ms: round(Math.max(...gaps)),
      frame_ms: round(frames[frames.length >> 1]), cpu_s: round(u.cpu - cpu), mem_mb: round(u.memory) };
  } finally {
    page?.close();
    stop();
    await sleep(300);
  }
}

if (!existsSync(o.book)) throw new Error(`${o.book} is missing. Run: cargo run --release -p testbooks -- bench testbooks/out/bench`);
for (let i = 0; loadavg()[0] > 3; i++) {
  if (i === 0) console.error(`load average is ${loadavg()[0].toFixed(2)}, waiting for 3 or less`);
  if (i === 30) { console.error("still too busy, giving up"); process.exit(1); }
  await sleep(10000);
}
const load = round(loadavg()[0]), results = [];
mkdirSync("bench/out", { recursive: true });
for (let i = 0; i < +o.runs; i++) {
  const r = { ...(await once()), load, at: new Date().toISOString() };
  console.log(JSON.stringify(r));
  appendFileSync(o.out, JSON.stringify(r) + "\n");
  results.push(r);
}
for (const k of ["total_ms", "from_press_ms", "longest_ms", "cpu_s", "mem_mb", "correct"]) {
  const v = results.map((r) => r[k]).filter((x) => x !== undefined).sort((a, b) => a - b);
  if (v.length) console.log(`${k.padEnd(14)} median ${v[v.length >> 1]}   range ${v[0]} to ${v.at(-1)}`);
}
process.exit(0);
