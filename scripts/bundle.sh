#!/bin/sh
# Builds "Muramasa Mac.app": the launcher (what opens) and the player (what it starts) as a Mac application, so that the program (and the game, once it is moved
# inside) is one folder: deleting it deletes both. Saves, trophies and settings stay in ~/.muramasa-mac.
#
#   scripts/bundle.sh [destination folder]          (default: dist/)
#
# Running it again over an existing bundle keeps the game that was moved inside it.
#
# The bundle holds no game. The launcher is the program the app opens: it chooses the game (or moves it into
# Contents/Resources/game, a decrypted game folder) and starts the player beside it in Contents/MacOS.
set -eu
cd "$(dirname "$0")/.."

dest="${1:-dist}"
# The launcher's version is the application's: the update page compares it with the releases'.
version="$(sed -n 's/^version = "\(.*\)"/\1/p' crates/launcher/Cargo.toml | head -1)"
app="$dest/Muramasa Mac.app"
stage="$dest/.Muramasa Mac.app.new"
cargo build --release -p player -p launcher -p studio
# Built beside the old bundle and swapped in at the end, so a failure leaves the old one, game included, untouched.
rm -rf "$stage"
app_final="$app"
app="$stage"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/player "$app/Contents/MacOS/player"
cp target/release/launcher "$app/Contents/MacOS/launcher"
# The tools for making a texture pack from one's own game (docs/texture-packs.md): they hold nothing of the game.
cp target/release/texture-studio "$app/Contents/MacOS/texture-studio"
cp target/release/pngpack "$app/Contents/MacOS/pngpack"
# The licence of the brush font built into the player goes with every copy of it.
cp crates/player/assets/YujiBoku-OFL.txt "$app/Contents/Resources/"

# The icon (made by scripts/make-app-icon.swift from the logo): the project's own picture, at the sizes macOS asks for.
icons="$(mktemp -d)/MuramasaMac.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" crates/player/assets/app-icon.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" crates/player/assets/app-icon.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/MuramasaMac.icns"
rm -rf "$(dirname "$icons")"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Muramasa Mac</string>
    <key>CFBundleDisplayName</key><string>Muramasa Mac</string>
    <key>CFBundleIdentifier</key><string>io.github.alountk.muramasa-mac</string>
    <key>CFBundleExecutable</key><string>launcher</string>
    <key>CFBundleIconFile</key><string>MuramasaMac</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleVersion</key><string>${version}</string>
    <key>CFBundleShortVersionString</key><string>${version}</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
</dict>
</plist>
PLIST

# The game moved into an earlier bundle comes along (a rename on the same volume, nothing is copied).
if [ -d "$app_final/Contents/Resources/game" ]; then
    mv "$app_final/Contents/Resources/game" "$app/Contents/Resources/game"
fi

# Ad-hoc signatures (Apple Silicon needs every executable signed). Signing the launcher, the bundle's main program,
# seals the whole bundle, so it is signed LAST: a helper signed after it breaks the seal ("nested code is modified or
# invalid") and the Update page refuses the download. The program is not notarised, so the first launch asks for
# confirmation.
for program in player texture-studio pngpack launcher; do
    codesign --force --sign - "$app/Contents/MacOS/$program" >/dev/null 2>&1 || echo "note: could not sign $program" >&2
done
# What the Update page of an installed copy checks. A game brought along from an earlier bundle is not part of the
# seal, so the check is made only without one.
if [ ! -e "$app/Contents/Resources/game" ]; then
    for program in player texture-studio pngpack launcher; do
        codesign --verify --strict "$app/Contents/MacOS/$program"
    done
fi
rm -rf "$app_final"
mv "$app" "$app_final"
echo "built: $app_final"
