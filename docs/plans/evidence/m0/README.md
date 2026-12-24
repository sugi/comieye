# M0 measurement notes

Run on 2026-12-24 from 10:13 to 10:14, in the container, on the owner's landscape screen.
The one-minute load average was 2.05 before the batch, shortly after a build. The machine has 24 threads.

`hold.jsonl` holds 9 runs: `jpeg-hold50`, `spread-hold50` and `portrait-hold50`, in that order, 3 times.
To repeat it, take `spike/` from commit `97be634`, replace `tauri-app/ui/main.js` with `main.js` and `electron-app/main.js` with
`electron-main.js`, and build `web-app` in release mode. Then run each mode alone:

```bash
export XDG_RUNTIME_DIR=/run/user/1000 BENCH_GPU_INFO=1 BENCH_OUT=$PWD/hold.jsonl
web-app synth.zip MODE electron ELECTRON --ozone-platform=wayland electron-app
```

In `portrait-hold50`, the server prepares pages for 2160x3840. The synthetic pages are 1800x2600 and are never
enlarged, so they are sent at their original size. The page then shrinks them to fit the landscape screen.

`scan.py DIR` creates 100,000 empty files, then compares them with SQLite rows. Three runs took 0.24 to 0.25 s,
with file information already in memory.
