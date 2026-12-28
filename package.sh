#!/bin/bash
# Builds packages into target/packages, for the system and processor that it runs on: Linux, or macOS on Apple silicon.
#   ./package.sh [FORMAT...]    deb, AppImage, tar.gz, rpm, pacman. Default: deb AppImage tar.gz. rpm needs rpmbuild
#                               On macOS: dmg, zip. Default: dmg. They are not signed by a known developer
# DEBFULLNAME and DEBEMAIL name the maintainer. Default: the name and address that git uses.
# COMIEYE_HOMEPAGE is the website, when it is not the one of the project.
set -euo pipefail
cd "$(dirname "$0")"
mac=
[ "$(uname)" != Darwin ] || mac=1
if [ $# = 0 ]; then
  if [ $mac ]; then set -- dmg; else set -- deb AppImage tar.gz; fi
fi
[ -x electron/node_modules/.bin/electron-builder ] || (cd electron && npm ci --no-fund --no-audit)
# Without the generator of test books.
./build.sh --locked -p comieye -p comieye-core
rm -rf target/licences
node scripts/licences.js target/licences
version=$(sed -n '/^\[workspace.package\]/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
name=${DEBFULLNAME:-$(git config user.name || echo comieye)}
email=${DEBEMAIL:-$(git config user.email || echo comieye@localhost)}
cd electron
if [ $mac ]; then
  exec nice npx --no-install electron-builder --mac "$@" --publish never "-c.extraMetadata.version=$version"
fi
# On its own, xz uses one core.
export XZ_DEFAULTS=${XZ_DEFAULTS:--T0}
# For the .tar.gz. The default, 9, takes minutes and saves less than 1 %.
export ELECTRON_BUILDER_COMPRESSION_LEVEL=${ELECTRON_BUILDER_COMPRESSION_LEVEL:-6}
nice npx --no-install electron-builder --linux "$@" --publish never \
  "-c.extraMetadata.version=$version" \
  ${COMIEYE_HOMEPAGE:+"-c.extraMetadata.homepage=$COMIEYE_HOMEPAGE"} \
  "-c.linux.maintainer=$name <$email>"
