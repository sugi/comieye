#!/bin/bash
# Builds packages for Linux on x86-64 into target/packages.
#   ./package.sh [FORMAT...]    deb, AppImage, tar.gz, rpm, pacman. Default: deb AppImage tar.gz. rpm needs rpmbuild
# DEBFULLNAME and DEBEMAIL name the maintainer, and COMIEYE_HOMEPAGE the website.
set -euo pipefail
cd "$(dirname "$0")"
[ $# -gt 0 ] || set -- deb AppImage tar.gz
[ -x electron/node_modules/.bin/electron-builder ] || (cd electron && npm ci --no-fund --no-audit)
./build.sh
rm -rf target/licences
node scripts/licences.js target/licences
version=$(sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
cd electron
nice npx --no-install electron-builder --linux "$@" --x64 --publish never \
  "-c.extraMetadata.version=$version" \
  "-c.extraMetadata.homepage=${COMIEYE_HOMEPAGE:-https://comieye.invalid}" \
  "-c.linux.maintainer=${DEBFULLNAME:-comieye} <${DEBEMAIL:-comieye@localhost}>"
