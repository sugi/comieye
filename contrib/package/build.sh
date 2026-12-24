#!/bin/bash
# Builds packages of the last commit for the processor of this computer on Debian 12, so that they also run on older systems. Needs podman.
#   contrib/package/build.sh [FORMAT...]    the formats and variables of package.sh. The result is in target/packages
set -euo pipefail
cd "$(dirname "$0")/../.."
podman build --tag comieye-package contrib/package
mkdir -p target/packages
export DEBFULLNAME=${DEBFULLNAME:-$(git config user.name)} DEBEMAIL=${DEBEMAIL:-$(git config user.email)}
git archive HEAD | podman run --rm --interactive --env DEBFULLNAME --env DEBEMAIL --env COMIEYE_HOMEPAGE \
  --volume "$PWD/target/packages:/out" comieye-package bash -euc '
    mkdir /src && cd /src && tar -x
    ./package.sh "$@"
    find target/packages -maxdepth 1 -type f \( -name "comieye*" \) -exec cp -t /out {} +' package "$@"
