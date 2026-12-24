const { app, BrowserWindow } = require("electron");
const url = process.argv.at(-1);
app.whenReady().then(() => {
  const w = new BrowserWindow({ width: 1280, height: 800, fullscreen: true, backgroundColor: "#000", autoHideMenuBar: true });
  w.loadURL(url);
  setTimeout(async () => {
    if (!process.env.BENCH_GPU_INFO) return;
    const s = app.getGPUFeatureStatus();
    console.error("gpu", s.gpu_compositing, s.rasterization, s.webgl2);
  }, 1500);
});
app.on("window-all-closed", () => app.quit());
