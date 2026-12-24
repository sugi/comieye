// Time of the list request over 100,000 generated books, with sorting and the total: node bench/search.js
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { loadavg, tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { fill } from "../ui/test/rows.ts";

const BOOKS = 100_000, LIMIT_MS = 100, ROUNDS = 5;
const searches = [
  // Terms that match every book are the slowest, because all of them are sorted.
  "", "zip", "第 巻", "第 巻 zip", "第 巻 zip [ ]", "-nothing", '"第1', "１巻",
  "猫", "佐藤", "ガーデン", "ｶﾞｰﾃﾞﾝ 高橋", "railway", "Silver Railway 第01巻", '"北の探偵"', "日常 -猫", "mystery sf",
  "smith -railway -猫 -探偵", "nothing like this", "真夜中のドラゴン 4987 第20巻",
];
const sorts = ["name", "added", "read", "size"].flatMap((s) => [[s, false], [s, true]]);

const data = mkdtempSync(join(tmpdir(), "comieye-search-"));
try {
  fill(data, "/generated", BOOKS);
  const program = spawn("target/release/comieye", ["app"], { stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, COMIEYE_DATA: data } });
  const { url, token } = JSON.parse(await new Promise((ok) => createInterface({ input: program.stdout }).once("line", ok)));
  const ask = async (search, sort, descending, offset = 0) => {
    const q = new URLSearchParams({ search, sort, descending, offset, limit: 200 }), start = performance.now();
    const r = await fetch(new URL(`/api/library/books?${q}`, url), { headers: { cookie: `comieye=${token}` } });
    const { total, books } = await r.json();
    return { ms: performance.now() - start, total, rows: books.length };
  };
  if ((await ask("", "name", false)).total !== BOOKS) throw new Error("the list is not complete");

  console.log(`load average ${loadavg()[0].toFixed(1)}, ${ROUNDS} rounds. Times in ms: median, slowest`);
  const median = (v) => v.sort((a, b) => a - b)[v.length >> 1], all = [];
  const line = (label, total, times) => {
    all.push(...times);
    console.log(`${median(times).toFixed(1).padStart(7)} ${Math.max(...times).toFixed(1).padStart(7)} ${String(total).padStart(8)} books  ${label}`);
  };
  for (const s of searches) {
    let total;
    const times = [];
    for (let i = 0; i < ROUNDS; i++) for (const [sort, descending] of sorts) {
      const r = await ask(s, sort, descending);
      ({ total } = r);
      times.push(r.ms);
    }
    line(s || "(no search)", total, times);
  }
  const times = [];
  for (let i = 0; i < ROUNDS * 8; i++) times.push((await ask("", "name", false, i * 2400)).ms);
  line("(scrolling)", BOOKS, times);
  const slowest = Math.max(...all);
  console.log(`slowest of ${all.length} requests: ${slowest.toFixed(1)} ms, limit ${LIMIT_MS} ms: ${slowest < LIMIT_MS ? "pass" : "FAIL"}`);
  program.kill();
  process.exitCode = slowest < LIMIT_MS ? 0 : 1;
} finally {
  rmSync(data, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
