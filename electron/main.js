const { app, BrowserWindow, dialog, session } = require("electron");
const { spawn } = require("node:child_process");
const { join } = require("node:path");
const { createInterface } = require("node:readline");

const program = process.env.COMIEYE_BIN ?? join(__dirname, "../target/release/comieye");
const args = process.argv.slice(1).filter((a) => !a.startsWith("--")).slice(app.isPackaged ? 0 : 1);

// The program ends when this pipe closes, which happens even if this process is killed.
const child = spawn(program, ["app", ...args], { stdio: ["pipe", "pipe", "inherit"] });
let quitting = false;

function fail(message) {
  if (quitting) return;
  quitting = true;
  dialog.showErrorBox("comieye", message);
  app.quit();
}

child.on("error", (e) => fail(`Cannot start ${program}\n${e.message}`));
child.on("exit", () => fail("comieye ended unexpectedly."));
const address = new Promise((ok) => createInterface({ input: child.stdout }).once("line", (l) => ok(JSON.parse(l))));

app.on("web-contents-created", (_, contents) => {
  contents.setWindowOpenHandler(() => ({ action: "deny" }));
  contents.on("will-navigate", async (e) => {
    if (new URL(e.url).origin !== new URL((await address).url).origin) e.preventDefault();
  });
});

app.whenReady().then(async () => {
  const { url, token, error } = await address;
  if (error) return fail(error);
  session.defaultSession.setPermissionRequestHandler((_, permission, done) => done(permission === "fullscreen"));
  await session.defaultSession.cookies.set({ url, name: "comieye", value: token, httpOnly: true, sameSite: "strict" });
  const w = new BrowserWindow({ width: 1280, height: 800, fullscreen: true, backgroundColor: "#000", autoHideMenuBar: true });
  w.removeMenu();
  // The reader stores its position when it is hidden. A page that is closed at once often loses that request.
  w.once("close", (e) => {
    e.preventDefault();
    w.hide();
    setTimeout(() => w.destroy(), 500);
  });
  w.webContents.on("before-input-event", (e, input) => {
    if (input.type !== "keyDown" || input.key !== "F11") return;
    e.preventDefault();
    w.setFullScreen(!w.isFullScreen());
  });
  await w.loadURL(url);
});
app.on("before-quit", () => { quitting = true; });
app.on("window-all-closed", () => app.quit());
