#!/bin/bash
# Checks that comieye.app draws a PDF page and opens a book in its window.
#   contrib/package/try-macos.sh APP BOOK.pdf
# Settings and history of the user are not touched.
set -euo pipefail
app=$1 book=$2
work=$(mktemp -d)
page=$work/page.jpg
export COMIEYE_DATA=$work/data
trap 'pkill -f "$app/Contents/MacOS/comieye" || true; rm -rf "$work"' EXIT
# The system refuses to load PDFium when the signatures do not fit together.
"$app/Contents/Resources/comieye/comieye" page "$book" 1 >"$page"
[ "$(head -c 2 "$page" | xxd -p)" = ffd8 ] || { echo "the page is not a JPEG" >&2; exit 1; }
open --env "COMIEYE_DATA=$COMIEYE_DATA" -a "$app" "$book"
sleep 20
for program in "$app/Contents/MacOS/comieye" "$app/Contents/Resources/comieye/comieye app" "$app/.*comieye Helper \(Renderer\)"; do
  pgrep -fl "$program" || { echo "$program does not run" >&2; ps -Ao pid,command | grep -i comieye >&2; exit 1; }
done
pkill -f "$app/Contents/MacOS/comieye"
sleep 5
if pgrep -fl "$app/"; then echo "comieye still runs after it was closed" >&2; exit 1; fi
[ -f "$COMIEYE_DATA/library.db" ] || { echo "there is no history in $COMIEYE_DATA" >&2; exit 1; }
