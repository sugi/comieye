const { app, BrowserWindow } = require("electron");
const url = process.argv.at(-1);
app.whenReady().then(() => {
  const w = new BrowserWindow({ width: 1280, height: 800, fullscreen: true, backgroundColor: "#000", autoHideMenuBar: true });
  w.loadURL(url);
  setTimeout(async () => {
    if (!process.env.BENCH_GPU_INFO) return;
    const s = app.getGPUFeatureStatus();
    const d = require("electron").screen.getPrimaryDisplay(); console.error("display", JSON.stringify({ b: d.bounds, sf: d.scaleFactor, rot: d.rotation, hz: d.displayFrequency, win: w.getBounds() }));
    console.error("gpu", s.gpu_compositing, s.rasterization, s.webgl2);
  }, 1500);
});
app.on("window-all-closed", () => app.quit());
