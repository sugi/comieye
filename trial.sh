#!/bin/bash
# ./trial.sh          open comieye with generated books only
# ./trial.sh serve    the same books in a web browser
# Settings, history and trash stay in testbooks/out/trial. Delete that folder to start again.
set -euo pipefail
cd "$(dirname "$0")"
[ -x target/release/comieye ] && [ -x target/release/testbooks ] || ./build.sh
here=$PWD open=xdg-open
# Programs of Windows do not know the paths of Git Bash.
case "$(uname)" in Darwin) open=open ;; MINGW*) here=$(pwd -W) open=explorer ;; esac
trial=$here/testbooks/out/trial
if [ ! -d "$trial/books" ]; then
  echo "Making the books. This takes about a minute the first time."
  nice target/release/testbooks set testbooks/out/set
  nice target/release/testbooks bench testbooks/out/bench
  rm -rf "$trial/new"
  mkdir -p "$trial/new"
  cp -al testbooks/out/set "$trial/new/One book for every case"
  cp -al testbooks/out/bench "$trial/new/Long books"
  mv "$trial/new" "$trial/books"
fi
[ -f "$trial/settings.toml" ] || cat > "$trial/settings.toml" <<T
[library]
roots = ["$trial/books"]

[[commands]]
name = "Open folder"
run = ["$open", "{dir}"]
T
# The trash follows XDG_DATA_HOME, so a book moved to the trash here never reaches your own.
export COMIEYE_DATA=$trial XDG_DATA_HOME=$trial/share
exec ./run.sh "$@"
