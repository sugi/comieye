// Medians and ranges per case and view, compared with the limits in the design spec: node bench/summary.js FILE
import { readFileSync } from "node:fs";

const rows = readFileSync(process.argv[2], "utf8").trim().split("\n").map((l) => JSON.parse(l));
const groups = Map.groupBy(rows, (r) => `${r.host} ${r.view} ${r.book.split("/").at(-1)} ${r.spread ? "spreads" : "single pages"}`);
for (const [name, g] of groups) {
  const longest = g[0].spread ? 100 : 70;
  const show = (k, limit) => {
    const v = g.map((r) => r[k]).sort((a, b) => a - b), median = v[v.length >> 1];
    return `${k} ${median} (${v[0]} to ${v.at(-1)}) ${limit ? (median <= limit ? "pass" : "FAIL") : ""}`;
  };
  console.log(`${name}, ${g.length} runs\n  ${[show("total_ms", 4400), show("from_press_ms"), show("longest_ms", longest),
    show("mem_mb", 1000), show("cpu_s")].join("\n  ")}`);
}
