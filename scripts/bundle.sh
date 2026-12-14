#!/bin/sh
# Builds "Muramasa Mac.app": the player as a Mac application, so that the program (and the game, once it is moved
# inside) is one folder: deleting it deletes both. Saves, trophies and settings stay in ~/.muramasa-rust.
#
#   scripts/bundle.sh [destination folder]          (default: dist/)
#
# The bundle holds no game. The player looks for it in Contents/Resources/game (a decrypted game folder), and
# otherwise asks for it on the first run.
set -eu
cd "$(dirname "$0")/.."

dest="${1:-dist}"
app="$dest/Muramasa Mac.app"
cargo build --release -p player
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/player "$app/Contents/MacOS/player"

# The icon: the project's own picture, at the sizes macOS asks for.
icons="$(mktemp -d)/MuramasaMac.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" crates/player/assets/icon.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" crates/player/assets/icon.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/MuramasaMac.icns"
rm -rf "$(dirname "$icons")"

cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Muramasa Mac</string>
    <key>CFBundleDisplayName</key><string>Muramasa Mac</string>
    <key>CFBundleIdentifier</key><string>io.github.alountk.muramasa-mac</string>
    <key>CFBundleExecutable</key><string>player</string>
    <key>CFBundleIconFile</key><string>MuramasaMac</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>0.0.1</string>
    <key>CFBundleShortVersionString</key><string>0.0.1</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
</dict>
</plist>
PLIST

# Ad-hoc signature: the program is not notarised, and a copy that was moved or edited should still launch.
codesign --force --deep --sign - "$app" >/dev/null 2>&1 || echo "note: could not sign the bundle" >&2
echo "built: $app"
