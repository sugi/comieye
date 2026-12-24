const { app, BrowserWindow, dialog, ipcMain, session } = require("electron");
const { spawn, spawnSync } = require("node:child_process");
const { readFileSync, writeFileSync } = require("node:fs");
const { join } = require("node:path");
const { createInterface } = require("node:readline");
const { fileURLToPath } = require("node:url");

const program = process.env.COMIEYE_BIN
  ?? (app.isPackaged ? join(process.resourcesPath, "comieye/comieye") : join(__dirname, "../target/release/comieye"));

// An installed comieye has one command for the window and everything else.
// An AppImage puts --no-sandbox before it on systems that restrict user namespaces.
const given = process.argv.slice(1), command = given.slice(given.findIndex((a) => !a.startsWith("--")));
if (app.isPackaged && ["help", "page", "password", "scan", "serve"].includes(command[0])) {
  const { status, error } = spawnSync(program, command, { stdio: "inherit" });
  if (error) console.error(`Cannot start ${program}: ${error.message}`);
  process.exit(status ?? 1);
}

const args = process.argv.slice(1).filter((a) => !a.startsWith("--")).slice(app.isPackaged ? 0 : 1)
  // File managers name files this way.
  .map((a) => (a.startsWith("file://") ? fileURLToPath(a) : a));

// The program ends when this pipe closes, which happens even if this process is killed.
const child = spawn(program, ["app", ...args], { stdio: ["pipe", "pipe", "inherit"] });
let quitting = false, origin = "";

async function fail(english, japanese = english, detail = "") {
  if (quitting) return;
  quitting = true;
  // Before that, the message would only go to the terminal.
  await app.whenReady();
  dialog.showErrorBox("comieye", (/^ja\b/i.test(app.getLocale()) ? japanese : english) + detail);
  app.quit();
}

child.on("error", (e) => fail(`Cannot start ${program}`, `${program} を起動できません`, `\n${e.message}`));
// Not on "exit", which can come before the line that says why.
child.on("close", async () => { if (!(await reported)) fail("comieye ended unexpectedly.", "comieye が予期せず終了しました。"); });
const lines = createInterface({ input: child.stdout });
const address = new Promise((ok) => lines.once("line", (l) => { origin = new URL(JSON.parse(l).url ?? "none:").origin; ok(JSON.parse(l)); }));
/** Whether comieye has told its own reason. */
const reported = Promise.race([address.then((a) => Boolean(a.error)), new Promise((ok) => lines.once("close", () => ok(false)))]);

const sizeFile = join(app.getPath("userData"), "window.json");

function lastSize() {
  try {
    const { width, height, maximized } = JSON.parse(readFileSync(sizeFile, "utf8"));
    if (width >= 200 && height >= 200) return { width, height, maximized: maximized === true };
  } catch {
    // The first start, or a damaged file.
  }
  return { width: 1280, height: 800, maximized: false };
}

function storeSize(size) {
  try {
    writeFileSync(sizeFile, JSON.stringify(size));
  } catch (e) {
    console.error(`Cannot store the window size: ${e.message}`);
  }
}

app.on("web-contents-created", (_, contents) => {
  contents.setWindowOpenHandler(() => ({ action: "deny" }));
  contents.on("will-navigate", (e) => {
    if (new URL(e.url).origin !== origin) e.preventDefault();
  });
});

app.whenReady().then(async () => {
  const { url, token, error } = await address;
  if (error) return fail(error);
  session.defaultSession.setPermissionRequestHandler((_, permission, done) => done(permission === "fullscreen"));
  await session.defaultSession.cookies.set({ url, name: "comieye", value: token, httpOnly: true, sameSite: "strict" });
  const fullscreen = app.commandLine.hasSwitch("fullscreen");
  const { maximized, ...size } = lastSize();
  const webPreferences = { preload: join(__dirname, "preload.js") };
  const w = new BrowserWindow({ ...size, fullscreen, backgroundColor: "#000", autoHideMenuBar: true, webPreferences });
  ipcMain.handle("choose-folders", async (_, title) =>
    (await dialog.showOpenDialog(w, { title: String(title), properties: ["openDirectory", "multiSelections"] })).filePaths);
  w.removeMenu();
  // A maximized window in full screen does not count as maximized, but it returns to that.
  let isLarge = maximized;
  w.on("maximize", () => { isLarge = true; });
  w.on("unmaximize", () => { if (!w.isFullScreen()) isLarge = false; });
  if (maximized && !fullscreen) w.maximize();
  // The reader stores its position when it is hidden. A page that is closed at once often loses that request.
  w.once("close", (e) => {
    e.preventDefault();
    const { width, height } = w.getNormalBounds();
    if (!fullscreen) storeSize({ width, height, maximized: isLarge });
    w.hide();
    setTimeout(() => w.destroy(), 500);
  });
  await w.loadURL(url);
});
app.on("before-quit", () => { quitting = true; });
app.on("window-all-closed", () => app.quit());
