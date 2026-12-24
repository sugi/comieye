#!/bin/bash
# Makes a folder with the .deb of each processor into an apt repository, signed with the key in APT_SIGNING_KEY. Needs apt-utils and gpg.
#   contrib/package/apt-index.sh FOLDER [PUBLIC_KEY]    default for the key: comieye.asc beside this script
set -euo pipefail
public=$(realpath -- "${2:-$(dirname "$0")/comieye.asc}")
: "${APT_SIGNING_KEY:?is the secret key, as text}"
cd "$1"

GNUPGHOME=$(mktemp -d)
export GNUPGHOME
trap 'gpgconf --kill all; rm -rf "$GNUPGHOME"' EXIT
gpg --batch --quiet --import <<<"$APT_SIGNING_KEY"

rm -f Packages Release InRelease
apt-ftparchive packages . >Packages
for processor in amd64 arm64; do grep -qx "Architecture: $processor" Packages; done
# Not into the folder, because it lists the files of the index that it finds there.
apt-ftparchive -o APT::FTPArchive::Release::Origin=comieye -o APT::FTPArchive::Release::Label=comieye \
  -o APT::FTPArchive::Release::Suite=stable -o APT::FTPArchive::Release::"Architectures=amd64 arm64" release . >"$GNUPGHOME/Release"
gpg --batch --yes --digest-algo SHA512 --clearsign --output InRelease "$GNUPGHOME/Release"
cp -- "$public" comieye.asc

# Users have the public key of the repository. A secret key that does not belong to it must not get out.
gpg --batch --yes --dearmor --output "$GNUPGHOME/public.gpg" comieye.asc
gpgv --keyring "$GNUPGHOME/public.gpg" InRelease
