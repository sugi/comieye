#!/bin/bash
# Signs the app in a .dmg of package.sh with a Developer ID, and has Apple check it. Runs only programs of macOS,
# so that no downloaded package sees the keys.
#   contrib/package/sign-macos.sh BUILT_DMG NEW_DMG
# MACOS_CERTIFICATE           the certificate "Developer ID Application" with its key, as .p12 in base64
# MACOS_CERTIFICATE_PASSWORD  the password of that .p12
# NOTARY_KEY                  the text of the .p8 key of App Store Connect
# NOTARY_KEY_ID, NOTARY_ISSUER
set -euo pipefail
built=$1 dmg=$2
for name in MACOS_CERTIFICATE MACOS_CERTIFICATE_PASSWORD NOTARY_KEY NOTARY_KEY_ID NOTARY_ISSUER; do
  [ -n "${!name:-}" ] || { echo "$name is not set" >&2; exit 1; }
done
here=$(cd "$(dirname "$0")/../.." && pwd)
umask 077
work=$(mktemp -d)
keychain=$work/sign.keychain-db
volume=$work/volume
app=$work/comieye.app
trap 'hdiutil detach -force "$volume" 2>/dev/null || true; security delete-keychain "$keychain" 2>/dev/null || true; rm -rf "$work"' EXIT

password=$(uuidgen)
printf %s "$MACOS_CERTIFICATE" | base64 -D >"$work/certificate.p12"
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -t 7200 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$work/certificate.p12" -k "$keychain" -f pkcs12 -P "$MACOS_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
# codesign looks for the certificates between this one and Apple in the search list.
security list-keychains -d user | tr -d '"' | xargs security list-keychains -d user -s "$keychain"
identity=$(security find-identity -v -p codesigning "$keychain" | awk '/Developer ID Application/ { print $2; exit }')
[ -n "$identity" ] || { echo "The .p12 holds no valid Developer ID Application certificate with its key" >&2; exit 1; }

sign() { codesign --force --timestamp --sign "$identity" --keychain "$keychain" "$@"; }
sign_program() { sign --options runtime --entitlements "$here/electron/entitlements-release.plist" "$@"; }

attach() { mkdir -p "$volume"; hdiutil attach "$1" -mountpoint "$volume" "${@:2}"; }
# Spotlight can hold a new volume for some seconds.
detach() {
  for _ in 1 2 3 4 5; do
    if hdiutil detach "$volume"; then return; fi
    sleep 5
  done
  return 1
}

attach "$built" -nobrowse -readonly
ditto "$volume/comieye.app" "$app"
detach

# From the inside to the outside, because each signature covers the ones within. The main program of a bundle is signed
# together with the bundle.
find "$app/Contents" -type f -print0 | while IFS= read -r -d '' file; do
  [[ "$file" != */Contents/MacOS/* && ! "$file" =~ \.framework/Versions/[^/]+/[^/]+$ ]] || continue
  case "$(file -b "$file")" in
    Mach-O*executable*) sign_program "$file" ;;
    Mach-O*) sign "$file" ;;
  esac
done
find "$app/Contents" -depth -type d \( -name '*.framework' -o -name '*.app' \) -print0 | while IFS= read -r -d '' bundle; do
  case "$bundle" in
    *.app) sign_program "$bundle" ;;
    *) sign "$bundle" ;;
  esac
done
sign_program "$app"
codesign --verify --deep --strict --verbose=2 "$app"

printf '%s\n' "$NOTARY_KEY" >"$work/notary.p8"
login=(--key "$work/notary.p8" --key-id "$NOTARY_KEY_ID" --issuer "$NOTARY_ISSUER")
# notarytool also ends without an error when Apple refuses the file.
notarize() {
  local id status
  xcrun notarytool submit "$1" "${login[@]}" --wait --timeout 45m --output-format plist >"$work/answer.plist" || true
  if ! id=$(plutil -extract id raw "$work/answer.plist") || ! status=$(plutil -extract status raw "$work/answer.plist"); then
    cat "$work/answer.plist" >&2
    return 1
  fi
  echo "$1: $status"
  [ "$status" = Accepted ] || { xcrun notarytool log "$id" "${login[@]}" >&2; return 1; }
}

# The app gets its own ticket, so that it also starts without a network after it was copied from the .dmg.
ditto -c -k --keepParent "$app" "$work/comieye.zip"
notarize "$work/comieye.zip"
xcrun stapler staple "$app"

# Only the app is replaced, so that the window keeps its layout.
hdiutil convert "$built" -format UDRW -o "$work/new.dmg"
attach "$work/new.dmg" -nobrowse
rm -rf "$volume/comieye.app"
ditto "$app" "$volume/comieye.app"
codesign --verify --deep --strict "$volume/comieye.app"
detach
rm -f "$dmg"
hdiutil convert "$work/new.dmg" -format UDZO -imagekey zlib-level=9 -o "$dmg"
sign "$dmg"
notarize "$dmg"
xcrun stapler staple "$dmg"
