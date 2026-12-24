// Time from the open request to the first page in the API, for a known ZIP book: node bench/open.js [BOOK] [--first]
// With --first, every run uses a new data folder, so nothing about the book is stored yet.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";

const first = process.argv.includes("--first");
const book = process.argv.slice(2).find((a) => !a.startsWith("--")) ?? "testbooks/out/bench/standard.zip";

async function start(data) {
  const p = spawn("target/release/comieye", ["app", book], { stdio: ["pipe", "pipe", "inherit"], env: { ...process.env, COMIEYE_DATA: data } });
  const { url, token } = JSON.parse(await new Promise((ok) => createInterface({ input: p.stdout }).once("line", ok)));
  return { p, base: new URL(url).origin, id: url.split("/").at(-1), headers: { cookie: `comieye=${token}` } };
}

async function open({ base, id, headers }) {
  const t = performance.now();
  await (await fetch(`${base}/api/books/${id}/open`, { method: "POST", headers })).json();
  await (await fetch(`${base}/api/books/${id}/units?spread=false&shift=false`, { headers })).json();
  const q = "w=3840&h=2160&fit=both&upscale=false&rtl=true&spread=false&shift=false&unit=0&forward=true";
  const r = (await fetch(`${base}/api/books/${id}/stream?${q}`, { headers })).body.getReader();
  let have = new Uint8Array(0), want = Infinity;
  while (have.length < want) {
    const { value } = await r.read();
    have = Buffer.concat([have, value]);
    if (have.length < 4) continue;
    const head = have.readUInt32LE(0);
    if (have.length >= 8 + head) want = 8 + head + have.readUInt32LE(4 + head);
  }
  const ms = performance.now() - t;
  await r.cancel();
  return ms;
}

const times = [];
for (let i = 0; i < 20; i++) {
  const data = mkdtempSync(join(tmpdir(), "comieye-open-"));
  let s = await start(data);
  if (!first) {
    // Once to store what is learned at the first opening, then again in a new process.
    await open(s);
    await new Promise((ok) => setTimeout(ok, 200));
    s.p.kill();
    s = await start(data);
  }
  times.push(await open(s));
  s.p.kill();
  await new Promise((ok) => setTimeout(ok, 50));
  rmSync(data, { recursive: true, force: true, maxRetries: 5 });
}
times.sort((a, b) => a - b);
console.log(`${first ? "first opening" : "known book"}: median ${times[10].toFixed(1)} ms, range ${times[0].toFixed(1)} to ${times.at(-1).toFixed(1)} ms`);
