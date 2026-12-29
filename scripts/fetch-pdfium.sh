#!/bin/bash
# Puts the PDFium library that PDF books need into lib/. Does nothing when the right one is there.
set -euo pipefail
cd "$(dirname "$0")/.."
# The release that the pdfium-render crate in Cargo.toml was written for.
release=8179
case "$(uname -sm)" in
  "Linux x86_64")
    build=linux-x64 library=libpdfium.so
    archive_sum=b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b
    library_sum=2132a56ef078b6f27ba38849ac7ea13cac80f808e9f054dc5a8450075397a393
    ;;
  "Linux aarch64")
    build=linux-arm64 library=libpdfium.so
    archive_sum=18bb6d568257b28d14f6c3b8bfb48caf73d4615b319ca4d43b424c2a03431d9f
    library_sum=c7a2be4bf1a1aa601a60ff951c1fc2db9a0840d0c5cfd83cdc389b34ed16424d
    ;;
  "Darwin arm64")
    build=mac-arm64 library=libpdfium.dylib
    archive_sum=44b7c6f55dd33454d0909728bd0adf6c86a8e141b36f07a6b6f50e228e1dfb46
    library_sum=fa68216ccec6dbdd3b9f46d7a8c921ebfdf942dd542c8f816738b87fcd0018b8
    ;;
  MINGW*\ x86_64)
    build=win-x64 library=pdfium.dll
    archive_sum=836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6
    library_sum=b9324fe77556753e24443b8ff1d03b39a3aa01ccd6e56e7debb82922438e8965
    ;;
  *)
    echo "fetch-pdfium.sh knows no PDFium for $(uname -sm)" >&2
    exit 1
    ;;
esac
sums=(sha256sum)
[ "$(uname)" != Darwin ] || sums=(shasum -a 256)
is() { echo "$1  $2" | "${sums[@]}" --check --status 2>/dev/null; }

if is $library_sum lib/$library && [ -f lib/pdfium-licenses/LICENSE ]; then exit 0; fi
mkdir -p lib
new=$(mktemp -d lib/new.XXXXXX)
trap 'rm -rf "$new"' EXIT
curl --fail --silent --show-error --location --retry 3 --output "$new/pdfium.tgz" \
  "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/$release/pdfium-$build.tgz"
if ! is $archive_sum "$new/pdfium.tgz"; then
  echo "the PDFium download does not have the expected checksum" >&2
  exit 1
fi
folder=lib
[ $library != pdfium.dll ] || folder=bin
tar -xzf "$new/pdfium.tgz" -C "$new" $folder/$library LICENSE licenses
rm -rf lib/pdfium-licenses
mv "$new/licenses" lib/pdfium-licenses
mv "$new/LICENSE" lib/pdfium-licenses/
mv "$new/$folder/$library" lib/
# .cargo/config.toml and the tests know one name for all systems. In Git Bash, ln makes a copy.
[ $library = libpdfium.so ] || ln -sf $library lib/libpdfium.so
