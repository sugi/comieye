#!/bin/bash
# ./run.sh [BOOK]          open the desktop window
# ./run.sh COMMAND ...     run a comieye command, such as page. See ./run.sh help
cd "$(dirname "$0")" || exit 1
program=target/release/comieye electron=electron/node_modules/electron/dist/electron
[ -x "$program" ] && [ -x "$electron" ] || ./build.sh || exit 1
case "${1:-}" in
  help|page|password|scan|serve) exec "$program" "$@" ;;
esac
args=()
for a in "$@"; do args+=("$(realpath -- "$a")"); done
[ -n "${WAYLAND_DISPLAY:-}" ] && set -- --ozone-platform=wayland || set --
exec "$electron" "$@" electron "${args[@]}"
