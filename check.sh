#!/bin/bash
# All checks except speed. Exits non-zero when one fails.
set -euo pipefail
cd "$(dirname "$0")"
# Cargo never removes the results of older builds.
if [ -d target/debug ] && [ "$(du -sm target/debug | cut -f1)" -gt "${COMIEYE_MAX_DEBUG_MB:-10000}" ]; then
  echo "target/debug is over the limit and is built again"
  cargo clean -q --profile dev
fi
[ -d ui/node_modules ] || (cd ui && npm ci --no-fund --no-audit)
scripts/fetch-pdfium.sh
(cd ui && npm run --silent build)

logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
declare -A jobs
start() { local name=$1; shift; "$@" >"$logs/$name" 2>&1 & jobs[$name]=$!; }
finish() {
  local failed=0 name
  for name in "${!jobs[@]}"; do
    if wait "${jobs[$name]}"; then echo "ok      $name"; else echo "FAILED  $name"; tail -n 60 "$logs/$name"; failed=1; fi
  done
  jobs=()
  return $failed
}

start format cargo fmt --all --check
start types npm --prefix ui run --silent types
start ui-unit npm --prefix ui run --silent unit
start bench-unit node --test bench/proc.test.js
start clippy nice cargo clippy -q --workspace --all-targets -- -D warnings
finish
nice cargo build -q --workspace
target/debug/testbooks set testbooks/out/set
start rust nice cargo test -q --workspace
start browser npm --prefix ui run --silent browser
finish
echo "all checks passed"
