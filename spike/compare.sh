#!/bin/bash
# Usage: ./compare.sh [BOOK.zip] [REPEATS]
# Held key at 50 pages/s: GPUI, Tauri through XWayland, Electron. Stay on one screen while it runs.
cd "$(dirname "$0")" || exit 1
book=${1:-data/synth.zip}; reps=${2:-3}
electron=${ELECTRON:-electron-app/node_modules/electron/dist/electron}
export BENCH_OUT=$PWD/compare.jsonl BENCH_GPU_INFO=1
missing=$(ldd bin/gpui-app bin/tauri-app "$electron" 2>&1 | grep 'not found' | sort -u)
[ -n "$missing" ] && { echo "$missing"; exit 1; }
[ -f "$BENCH_OUT" ] && mv "$BENCH_OUT" "$BENCH_OUT.$(date +%s).jsonl"
cat "$book" > /dev/null
run() {
  local log=$1; shift
  timeout 50 "$@" 2> "last-$log.log" || echo "FAILED: $log (see last-$log.log)"
  sleep 1
}
for r in $(seq "$reps"); do
  run gpui bin/gpui-app "$book" hold50
  run tauri-x11 env GDK_BACKEND=x11 bin/tauri-app "$book" jpeg-hold50
  for m in jpeg-hold50 raw-hold50; do
    run "electron-$m" bin/web-app "$book" "$m" electron "$electron" ${ELECTRON_FLAGS:---ozone-platform=wayland} electron-app
  done
done
python3 summary.py "$BENCH_OUT"
grep -h '^gpu ' last-electron-*.log | sort -u
