#!/bin/bash
# All checks except speed. Exits non-zero when one fails.
#   ./check.sh [PART...]    lint, rust, browser. Default: all
set -euo pipefail
cd "$(dirname "$0")"
[ $# -gt 0 ] || set -- lint rust browser
for part; do
  case $part in lint | rust | browser) ;; *) echo "There is no part $part" >&2; exit 2 ;; esac
done
parts=$*
wants() { [[ " $parts " == *" $1 "* ]]; }
# Cargo never removes the results of older builds.
if [ -d target/debug ] && [ "$(du -sm target/debug | cut -f1)" -gt "${COMIEYE_MAX_DEBUG_MB:-10000}" ]; then
  echo "target/debug is over the limit and is built again"
  cargo clean -q --profile dev
fi
[ -d ui/node_modules ] || (cd ui && npm ci --no-fund --no-audit)
scripts/fetch-pdfium.sh
(cd ui && npm run --silent build)

# The tests of the server run in one process, and macOS allows it 256 open files at first.
[ "$(uname)" != Darwin ] || ulimit -n 4096

# The log of GitHub is the only one there.
lines=60
[ -z "${CI:-}" ] || lines=+1
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
# macOS has bash 3.2, without associative arrays.
names=() pids=()
start() { names+=("$1"); local log=$logs/$1; shift; "$@" >"$log" 2>&1 & pids+=($!); }
finish() {
  local failed=0 i name
  for i in "${!names[@]}"; do
    name=${names[$i]}
    if wait "${pids[$i]}"; then echo "ok      $name"; else echo "FAILED  $name"; tail -n "$lines" "$logs/$name"; failed=1; fi
  done
  names=() pids=()
  return $failed
}

if wants lint; then
  start format cargo fmt --all --check
  start types npm --prefix ui run --silent types
  start ui-unit npm --prefix ui run --silent unit
  # The speed checks read /proc.
  [ "$(uname)" != Linux ] || start bench-unit node --test bench/proc.test.js
  start clippy nice cargo clippy -q --workspace --all-targets -- -D warnings
  finish
fi
if wants rust || wants browser; then
  nice cargo build -q --workspace
  if wants rust; then start rust nice cargo test -q --workspace --no-fail-fast; fi
  if wants browser; then
    target/debug/testbooks set testbooks/out/set
    start browser npm --prefix ui run --silent browser
  fi
  finish
fi
echo "all checks passed: $parts"
