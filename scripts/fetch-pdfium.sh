#!/bin/bash
# Puts the PDFium library that PDF books need into lib/. Does nothing when the right one is there.
set -euo pipefail
cd "$(dirname "$0")/.."
# The release that the pdfium-render crate in Cargo.toml was written for.
release=8179
archive_sum=b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b
library_sum=2132a56ef078b6f27ba38849ac7ea13cac80f808e9f054dc5a8450075397a393
is() { echo "$1  $2" | sha256sum --check --status 2>/dev/null; }

if is $library_sum lib/libpdfium.so && [ -f lib/pdfium-licenses/LICENSE ]; then exit 0; fi
if [ "$(uname -sm)" != "Linux x86_64" ]; then
  echo "fetch-pdfium.sh knows no PDFium for $(uname -sm)" >&2
  exit 1
fi
mkdir -p lib
new=$(mktemp -d lib/new.XXXXXX)
trap 'rm -rf "$new"' EXIT
curl --fail --silent --show-error --location --retry 3 --output "$new/pdfium.tgz" \
  "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/$release/pdfium-linux-x64.tgz"
if ! is $archive_sum "$new/pdfium.tgz"; then
  echo "the PDFium download does not have the expected checksum" >&2
  exit 1
fi
tar -xzf "$new/pdfium.tgz" -C "$new" lib/libpdfium.so LICENSE licenses
rm -rf lib/pdfium-licenses
mv "$new/licenses" lib/pdfium-licenses
mv "$new/LICENSE" lib/pdfium-licenses/
mv "$new/lib/libpdfium.so" lib/
