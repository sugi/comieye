#!/bin/bash
# ./run.sh [BOOK]          open the desktop window
# ./run.sh COMMAND ...     run a comieye command, such as page. See ./run.sh help
here=$(dirname "$(realpath -- "$0")")
program=$here/target/release/comieye electron=$here/electron/node_modules/electron/dist/electron
[ "$(uname)" != Darwin ] || electron=$here/electron/node_modules/electron/dist/Electron.app/Contents/MacOS/Electron
case "$(uname)" in MINGW*) program+=.exe electron+=.exe ;; esac
[ -x "$program" ] && [ -x "$electron" ] || "$here/build.sh" || exit 1
case "${1:-}" in
  help|page|password|scan|serve) exec "$program" "$@" ;;
esac
args=()
for a in "$@"; do args+=("$(realpath -- "$a")"); done
[ -n "${WAYLAND_DISPLAY:-}" ] && set -- --ozone-platform=wayland || set --
exec "$electron" "$@" "$here/electron" "${args[@]}"
