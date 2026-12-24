#!/bin/bash
# Usage: ./run.sh [BOOK.zip] [REPEATS]
# Opens full-screen windows one after another. Do not touch the machine while it runs.
cd "$(dirname "$0")" || exit 1
book=${1:-data/synth.zip}; reps=${2:-3}
export BENCH_OUT=${BENCH_OUT:-$PWD/results.jsonl}
missing=$(ldd bin/gpui-app bin/tauri-app 2>&1 | grep -E 'not found' | sort -u)
if [ -n "$missing" ]; then
  echo "$missing"
  echo "On Debian: apt install libwebkit2gtk-4.1-0 libxkbcommon-x11-0 mesa-vulkan-drivers"
  exit 1
fi
if [ ! -f "$book" ]; then mkdir -p data; bin/gen data/synth.zip 200 || exit 1; fi
[ -f "$BENCH_OUT" ] && mv "$BENCH_OUT" "$BENCH_OUT.$(date +%s)"
cat "$book" > /dev/null
for r in $(seq "$reps"); do
  for m in "gpui max" "tauri raw-max" "tauri jpeg-max" "tauri orig-max" "gpui hold50" "tauri raw-hold50" "tauri jpeg-hold50"; do
    set -- $m
    timeout 40 "bin/$1-app" "$book" "$2" 2> "last-$1.log" || echo "FAILED: $m (see last-$1.log)"
    sleep 1
  done
done
python3 summary.py "$BENCH_OUT"
