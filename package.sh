#!/bin/bash
# Builds packages for Linux into target/packages, for the processor that it runs on: x86-64 or arm64.
#   ./package.sh [FORMAT...]    deb, AppImage, tar.gz, rpm, pacman. Default: deb AppImage tar.gz. rpm needs rpmbuild
# DEBFULLNAME and DEBEMAIL name the maintainer. Default: the name and address that git uses.
# COMIEYE_HOMEPAGE is the website, when it is not the one of the project.
set -euo pipefail
cd "$(dirname "$0")"
[ $# -gt 0 ] || set -- deb AppImage tar.gz
[ -x electron/node_modules/.bin/electron-builder ] || (cd electron && npm ci --no-fund --no-audit)
# Without the generator of test books.
./build.sh -p comieye -p comieye-core
rm -rf target/licences
node scripts/licences.js target/licences
version=$(sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
name=${DEBFULLNAME:-$(git config user.name || echo comieye)}
email=${DEBEMAIL:-$(git config user.email || echo comieye@localhost)}
cd electron
# xz uses one core on its own, and compressing the .deb takes minutes then.
export XZ_DEFAULTS=${XZ_DEFAULTS:--T0}
nice npx --no-install electron-builder --linux "$@" --publish never \
  "-c.extraMetadata.version=$version" \
  ${COMIEYE_HOMEPAGE:+"-c.extraMetadata.homepage=$COMIEYE_HOMEPAGE"} \
  "-c.linux.maintainer=$name <$email>"
