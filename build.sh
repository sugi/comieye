#!/bin/bash
# Builds everything that run.sh needs.
#   ./build.sh [OPTION...]    options for cargo that choose the packages. Default: --workspace
set -euo pipefail
cd "$(dirname "$0")"
[ -d ui/node_modules ] || (cd ui && npm ci --no-fund --no-audit)
[ -d electron/node_modules ] || (cd electron && npm ci --no-fund --no-audit)
electron=electron/node_modules/electron/dist/electron
[ "$(uname)" != Darwin ] || electron=electron/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron
case "$(uname)" in MINGW*) electron=electron/node_modules/electron/dist/electron.exe ;; esac
[ -x "$electron" ] || (cd electron/node_modules/electron && node install.js)
scripts/fetch-pdfium.sh
(cd ui && npm run --silent build)
nice cargo build -q --release "${@:---workspace}"
