#!/bin/bash
# Checks that comieye.app draws a PDF page and opens a book in its window.
#   contrib/package/try-macos.sh APP BOOK.pdf
set -euo pipefail
app=$1 book=$2
page=$(mktemp)
trap 'rm -f "$page"' EXIT
# The system refuses to load PDFium when the signatures do not fit together.
"$app/Contents/Resources/comieye/comieye" page "$book" 1 >"$page"
[ "$(head -c 2 "$page" | xxd -p)" = ffd8 ] || { echo "the page is not a JPEG" >&2; exit 1; }
open -a "$app" "$book"
sleep 20
for program in "Contents/MacOS/comieye" "Contents/Resources/comieye/comieye app" "comieye Helper \(Renderer\)"; do
  pgrep -fl "$program" || { echo "$program does not run" >&2; ps -Ao pid,command | grep -i comieye >&2; exit 1; }
done
osascript -e 'quit app "comieye"' || pkill -f "Contents/MacOS/comieye"
