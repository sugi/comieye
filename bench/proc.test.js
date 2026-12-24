import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { test } from "node:test";
import { usage } from "./proc.js";

test("adds up a process tree like a sum of smaps_rollup", async () => {
  const c = spawn("sh", ["-c", "node -e 'x=Buffer.alloc(9e7,1);setInterval(()=>x[0],999)' & wait"], { detached: true });
  try {
    await new Promise((ok) => setTimeout(ok, 700));
    const pids = execFileSync("ps", ["-o", "pid=", "-g", String(c.pid)], { encoding: "utf8" }).trim().split(/\s+/);
    const sum = execFileSync("awk", ["/^Pss:/{s+=$2} END{print s/1024}", ...pids.map((p) => `/proc/${p}/smaps_rollup`)]);
    const { memory } = usage([c.pid]);
    assert.ok(memory > 80);
    assert.ok(Math.abs(memory / +sum - 1) < 0.05, `${memory} and ${sum}`);
  } finally {
    process.kill(-c.pid);
  }
});

test("a process that cannot be read is an error", { skip: process.getuid() === 0 }, () => {
  assert.throws(() => usage([1]), /cannot read the memory/);
});
