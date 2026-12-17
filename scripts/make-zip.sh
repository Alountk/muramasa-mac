#!/bin/sh
# Builds the file a release carries: the application as a zip, named the way the launcher's Update page looks for it.
#
#   scripts/make-zip.sh [destination folder]          (default: dist/)
#
# The zip holds no game: it is built in a fresh folder, so nothing moved into an earlier bundle comes along. The
# application and `recomplauncher.json` sit at the top of it, side by side, which is where RecompLauncher reads the
# file (docs/recomplauncher.md). It prints the size and SHA-256, which the GitHub release shows too (the launcher
# checks the download against them).
set -eu
cd "$(dirname "$0")/.."

dest="${1:-dist}"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' crates/launcher/Cargo.toml | head -1)"
zip="$dest/Muramasa-Mac-$version-macos-arm64.zip"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
scripts/bundle.sh "$stage"
mkdir -p "$dest"
rm -f "$zip"
cp recomplauncher.json "$stage/recomplauncher.json"
# No parent folder: the application and the file are the top of the zip.
ditto -c -k --norsrc --noextattr "$stage" "$zip"
echo "zip:    $zip"
echo "size:   $(stat -f %z "$zip")"
echo "sha256: $(shasum -a 256 "$zip" | cut -d' ' -f1)"
