const { app, BrowserWindow, dialog, ipcMain, Menu, session } = require("electron");
const { spawn, spawnSync } = require("node:child_process");
const { readFileSync, writeFileSync } = require("node:fs");
const { join } = require("node:path");
const { createInterface } = require("node:readline");
const { fileURLToPath } = require("node:url");

const name = process.platform === "win32" ? "comieye.exe" : "comieye";
const program = process.env.COMIEYE_BIN
  ?? (app.isPackaged ? join(process.resourcesPath, `comieye/${name}`) : join(__dirname, "../target/release", name));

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

const isMac = process.platform === "darwin";
/** Books from Finder, which does not name them on the command line. They can come before the window is there. */
const asked = [];
let openAsked = () => {};
app.on("open-file", (e, path) => { e.preventDefault(); asked.push(path); openAsked(); });

// The program ends when this pipe closes, which happens even if this process is killed.
const child = spawn(program, ["app", ...args], { stdio: ["pipe", "pipe", "inherit"], windowsHide: true });
let quitting = false, origin = "";

const TROUBLE = {
  ended: {
    en: "comieye ended unexpectedly.", de: "comieye wurde unerwartet beendet.", es: "comieye se ha cerrado inesperadamente.",
    fr: "comieye s’est arrêté de façon inattendue.",
    ja: "comieye が予期せず終了しました。", ko: "comieye가 예기치 않게 종료되었습니다.",
    "zh-CN": "comieye 意外退出。", "zh-TW": "comieye 意外結束。",
  },
  noStart: {
    en: "comieye cannot be started.", de: "comieye lässt sich nicht starten.", es: "No se puede iniciar comieye.",
    fr: "Impossible de lancer comieye.",
    ja: "comieye を起動できません。", ko: "comieye를 시작할 수 없습니다.",
    "zh-CN": "无法启动 comieye。", "zh-TW": "無法啟動 comieye。",
  },
};
const own = (texts) => texts[app.getLocale()] ?? texts[app.getLocale().split("-")[0]] ?? texts.en;

/** The message is a text, or one of `TROUBLE`. The language is only known when the app is ready. */
async function fail(message, detail = "") {
  if (quitting) return;
  quitting = true;
  // Before that, the message would only go to the terminal.
  await app.whenReady();
  dialog.showErrorBox("comieye", (typeof message === "string" ? message : own(message)) + detail);
  app.quit();
}

child.on("error", (e) => fail(TROUBLE.noStart, `\n${e.message}`));
// Not on "exit", which can come before the line that says why.
child.on("close", async () => { if (!(await reported)) fail(TROUBLE.ended); });
const lines = createInterface({ input: child.stdout });
const address = new Promise((ok) => lines.once("line", (l) => { origin = new URL(JSON.parse(l).url ?? "none:").origin; ok(JSON.parse(l)); }));
/** The page of a book, from comieye. It answers in the order of the questions. */
const waiting = [];
address.then(() => lines.on("line", (l) => waiting.shift()?.(JSON.parse(l))));
const pageOf = (path) => new Promise((ok) => { waiting.push(ok); child.stdin.write(`${JSON.stringify({ open: path })}\n`); });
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
  // On macOS, `fullscreen: false` would forbid full screen for good.
  if (fullscreen) size.fullscreen = true;
  // Its shortcuts are how a Mac quits, closes and copies. The default menu also has some that reload the page.
  if (isMac) Menu.setApplicationMenu(Menu.buildFromTemplate(["appMenu", "fileMenu", "editMenu", "windowMenu"].map((role) => ({ role }))));
  const w = new BrowserWindow({ ...size, backgroundColor: "#000", autoHideMenuBar: true, webPreferences });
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
  // Of several books at once, the last one stays.
  const openLast = async () => {
    const { page, error } = await pageOf(asked.splice(0).at(-1));
    if (error) dialog.showErrorBox("comieye", error);
    return page;
  };
  await w.loadURL(new URL((asked.length && await openLast()) || url, url).href);
  openAsked = async () => {
    const page = await openLast();
    if (w.isDestroyed()) return;
    if (page) await w.webContents.executeJavaScript(`location.hash = ${JSON.stringify(page)}`);
    if (w.isMinimized()) w.restore();
    w.focus();
  };
  if (asked.length) openAsked();
});
app.on("before-quit", () => { quitting = true; });
app.on("window-all-closed", () => app.quit());
