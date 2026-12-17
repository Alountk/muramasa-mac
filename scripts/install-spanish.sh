#!/bin/sh
# Installs the Spanish translation of the Muramasa Team (v0.98) for the player, from the user's own copy of the patch
# and of the game's 1.06 update. Nothing of either is part of this repository.
#
# The translation is the Muramasa Team's work, as its page credits it: romhacking Darkshadow3582 and FluffyRacoon;
# translation FluffyRacoon and Darkshadow3582; proofreading Darkshadow3582; graphics Darkshadow3582 and FluffyRacoon.
# Its page, where the patch comes from:
#   https://tradusquare.es/proyectos/muramasa-rebirth/
#
#   scripts/install-spanish.sh <patch folder> <NinPriPatch.cpk of the update> [destination]
#
# The destination is the `lang/es` folder beside the player's settings file: that of MURAMASA_SETTINGS when it is
# set, else RECOMPLAUNCHER_DATA when it is set (as under RecompLauncher), else ~/.muramasa-mac/lang/es.
set -eu

if [ $# -lt 2 ]; then
    echo "usage: $0 <patch folder> <NinPriPatch.cpk> [destination]" >&2
    exit 2
fi
patch=$1
original=$2
if [ -n "${3:-}" ]; then
    destination=$3
elif [ -n "${MURAMASA_SETTINGS:-}" ]; then
    destination=$(dirname "$MURAMASA_SETTINGS")/lang/es
elif [ -n "${RECOMPLAUNCHER_DATA:-}" ]; then
    destination=$RECOMPLAUNCHER_DATA/lang/es
else
    destination=${HOME:?name a destination, or set HOME}/.muramasa-mac/lang/es
fi
archive="$patch/parcheador/Mara.Patcher_Data/StreamingAssets/update-vita.zip"

if ! command -v xdelta3 >/dev/null; then
    echo "xdelta3 is needed: brew install xdelta" >&2
    exit 1
fi
for file in "$archive" "$original"; do
    if [ ! -f "$file" ]; then
        echo "not found: $file" >&2
        exit 1
    fi
done

# `mv` onto a folder would put the file inside it and report success.
if [ -d "$destination/NinPriPatch.cpk" ]; then
    echo "there is a folder where the file goes: $destination/NinPriPatch.cpk" >&2
    exit 1
fi

# Worked on inside the destination, so that the last step is a rename on one disk: an interrupted install leaves the
# translation that was there, never half of a new one.
mkdir -p "$destination"
work=$(mktemp -d "$destination/.install.XXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' HUP INT TERM

# The archive is LZMA-compressed, which `unzip` cannot read. Only the two entries needed are taken, under names of
# our own. The patch names the file it applies to by its MD5.
python3 -I - "$archive" "$original" "$work/patch.xdelta" <<'PY'
import hashlib, json, sys, zipfile

archive, original, delta = sys.argv[1:4]
with zipfile.ZipFile(archive) as z:
    wanted = json.loads(z.read("data.json").decode("utf-8-sig"))["FilesInfo"]["ListMd5Files"][0]
    with open(delta, "wb") as out:
        out.write(z.read("GAME/NinPriPatch.cpk.xdelta"))
with open(original, "rb") as f:
    found = hashlib.md5(f.read()).hexdigest()
if found != wanted:
    sys.exit(f"{original} is not the file this patch is for (the 1.06 update's NinPriPatch.cpk)")
PY

xdelta3 -d -s "$original" "$work/patch.xdelta" "$work/NinPriPatch.cpk"
mv "$work/NinPriPatch.cpk" "$destination/NinPriPatch.cpk"
echo "installed in $destination: choose Spanish in the player's menu (F1)"
