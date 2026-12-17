#!/bin/sh
# Builds the file a release carries: the application as a zip, named the way the launcher's Update page looks for it.
#
#   scripts/make-zip.sh [destination folder]          (default: dist/)
#
# The zip holds no game: it is built in a fresh folder, so nothing moved into an earlier bundle comes along. It prints
# the size and SHA-256, which the GitHub release shows too (the launcher checks the download against them).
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
ditto -c -k --keepParent "$stage/Muramasa Mac.app" "$zip"
echo "zip:    $zip"
echo "size:   $(stat -f %z "$zip")"
echo "sha256: $(shasum -a 256 "$zip" | cut -d' ' -f1)"
