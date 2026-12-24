// Turns to the last page in the desktop window, closes the window at once and reads the stored position.
// node docs/plans/evidence/p11/close-window.mjs [RUNS] [ELECTRON]
// Needs `cargo build` and the test books. Opens no window, because Electron runs without a display.
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { connect } from "../../../../bench/cdp.js";

const repository = join(import.meta.dirname, "../../../..");
const [runs = "10", electron = join(repository, "electron/node_modules/electron/dist/electron")] = process.argv.slice(2);
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const stored = [], ended = [];
for (let i = 0; i < +runs; i++) {
  const temp = mkdtempSync(join(tmpdir(), "comieye-close-")), shell = join(temp, "shell");
  mkdirSync(shell);
  writeFileSync(join(shell, "package.json"), '{ "name": "comieye", "main": "main.cjs" }');
  // The same as closing it from the window manager. `window.close()` in the page takes another path.
  writeFileSync(join(shell, "main.cjs"), `process.on("SIGUSR2", () => require("electron").BrowserWindow.getAllWindows()[0].close());
    require(${JSON.stringify(join(repository, "electron/main.js"))});`);
  const env = { ...process.env, COMIEYE_DATA: join(temp, "data"), COMIEYE_BIN: join(repository, "target/debug/comieye") };
  for (const name of ["DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR"]) delete env[name];
  const e = spawn(electron, ["--ozone-platform=headless", "--disable-gpu", "--remote-debugging-port=0", `--user-data-dir=${temp}/profile`,
    shell, join(repository, "testbooks/out/set/jpeg-grey.zip")], { env, stdio: ["ignore", "ignore", "pipe"] });
  const gone = new Promise((ok) => e.once("exit", ok));
  const port = await new Promise((ok) => createInterface({ input: e.stderr }).on("line", (l) => {
    const m = l.match(/DevTools listening on ws:\/\/[^:]+:(\d+)/);
    if (m) ok(+m[1]);
  }));
  const page = await connect(port, (u) => u.startsWith("http"));
  const shown = async (want) => {
    for (let k = 0; k < 1000; k++) {
      if ((await page.evaluate("document.querySelector('.stage')?.dataset.pages")) === want) return;
      await sleep(5);
    }
    throw new Error(`page ${want} was not shown`);
  };
  await shown("0");
  await sleep(1500);
  for (const type of ["keyDown", "keyUp"]) await page.send("Input.dispatchKeyEvent", { type, key: "End", code: "End", windowsVirtualKeyCode: 35 });
  await shown("8");
  const t = Date.now();
  e.kill("SIGUSR2");
  await gone;
  ended.push(Date.now() - t);
  await sleep(200);
  stored.push(execFileSync("sqlite3", [join(temp, "data/library.db"), "SELECT page FROM positions"], { encoding: "utf8" }).trim());
  rmSync(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
}
console.log(`position kept in ${stored.filter((p) => p === "8").length} of ${runs} runs`);
console.log(`the program ended after ${Math.min(...ended)} to ${Math.max(...ended)} ms`);
process.exit(0);
