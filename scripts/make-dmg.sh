#!/bin/sh
# Builds a disk image for people who download the application by hand: the application and a link to /Applications.
#
#   scripts/make-dmg.sh [destination folder]          (default: dist/)
#
# It is an extra. The launcher's Update page and RecompLauncher both use the zip (scripts/make-zip.sh), and the zip is
# the one that is named in a way they look for: this file is named `.dmg`, so neither picks it. Like the zip it holds
# no game, and the programs in it are signed the way the bundle script signs them (not notarised).
set -eu
cd "$(dirname "$0")/.."

dest="${1:-dist}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' crates/launcher/Cargo.toml | head -1)"
dmg="$dest/Muramasa-Mac-$version-macos-arm64.dmg"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
scripts/bundle.sh "$stage/image"
ln -s /Applications "$stage/image/Applications"
mkdir -p "$dest"
rm -f "$dmg"
hdiutil create -quiet -volname "Muramasa Mac" -srcfolder "$stage/image" -format UDZO -fs HFS+ "$dmg"
echo "dmg:    $dmg"
echo "size:   $(stat -f %z "$dmg")"
echo "sha256: $(shasum -a 256 "$dmg" | cut -d' ' -f1)"
