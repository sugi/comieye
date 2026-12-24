import { readFileSync, readdirSync } from "node:fs";

const gone = (e) => e.code === "ENOENT" || e.code === "ESRCH";

/** CPU seconds and proportional memory (MB) of the given processes and all their descendants. */
export function usage(roots) {
  const procs = new Map();
  for (const name of readdirSync("/proc")) {
    if (!/^\d+$/.test(name)) continue;
    try {
      const f = readFileSync(`/proc/${name}/stat`, "utf8").split(") ").at(-1).split(" ");
      procs.set(+name, { parent: +f[1], state: f[0], cpu: (+f[11] + +f[12]) / 100 });
    } catch (e) {
      if (!gone(e)) throw e;
    }
  }
  const mine = [...procs.keys()].filter((pid) => {
    for (let p = pid; procs.has(p); p = procs.get(p).parent) if (roots.includes(p)) return true;
    return false;
  });
  let cpu = 0, memory = 0;
  for (const pid of mine) {
    cpu += procs.get(pid).cpu;
    if (procs.get(pid).state === "Z") continue;
    try {
      memory += +readFileSync(`/proc/${pid}/smaps_rollup`, "utf8").match(/^Pss:\s+(\d+)/m)[1] / 1024;
    } catch (e) {
      if (!gone(e)) throw new Error(`cannot read the memory of process ${pid}: ${e.message}`);
    }
  }
  return { cpu, memory, pids: mine };
}
