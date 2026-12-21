# RecompLauncher

[RecompLauncher](https://recomplauncher.com) can install, set up and start this program for a player. The file it
reads is [`recomplauncher.json`](../recomplauncher.json); every release zip carries it at the top, beside
`Muramasa Mac.app` (`scripts/make-zip.sh`). The rules it follows are RecompLauncher's own
([ADD-SUPPORT.md](https://github.com/elripalda/RecompLauncher/blob/main/docs/ADD-SUPPORT.md)).

## What a player does

1. Installs the release from RecompLauncher.
2. Picks their **decrypted** game folder (`app0/`, `patch0/`, optionally `addcont0/`). The launcher checks that
   `app0/NinPri.cpk` is in it. The game as the console keeps it (encrypted) is not read, and nothing here decrypts it.
3. Presses Play. RecompLauncher runs `Muramasa Mac.app/Contents/MacOS/player --game=<folder>`: the game starts at once,
   without this program's own launcher window.

4. Optionally, picks a **texture pack** (a `.muratex` file, or a folder of its pictures) in the same place, under
   Add-ons. The player reads it where it is kept, so it is not lost when the game is uninstalled. See
   `docs/texture-packs.md`.

The game's files are never copied into the install. The folder is read where the player has it.

## What changes when RecompLauncher starts the program

It sets `RECOMPLAUNCHER=1` and `RECOMPLAUNCHER_DATA`. Then:

- **Everything the program writes goes to `RECOMPLAUNCHER_DATA`** (`recompdata` in the game's folder): `settings.txt`,
  `savedata/` (saves and trophies), `packs/` and `plugins/` (texture packs). Without the variable the place is
  `~/.muramasa-mac/`, as before. `MURAMASA_SETTINGS` and `MURAMASA_SAVEDATA` still win over both.
- **The program never updates itself**: the launcher does not look for a newer version and its Update page says
  "RecompLauncher keeps this up to date." (`docs/updates.md` is for a copy that runs on its own.)
- **`--texture-pack=<file or folder>`**: the pack to play with, in place of the one `settings.txt` names. A `.muratex`
  file is unpacked once into `cache/texture-packs/` in the data folder (again only when the file changes, and what it
  left before is removed); a folder is read where it is. A pack that cannot be used is said on stderr and the game
  draws its own pictures: a pack is never a reason not to play. RecompLauncher leaves the option out when no pack was
  picked.
- **`--game=<folder>`** is also an option of the player for anything else that starts it: the folder is played and not
  remembered. If it is not a game the player can run it says why on stderr and exits with code `3`, which
  `recomplauncher.json` turns into a message.

Without these, nothing changes: the player and the launcher behave as before.

## What is not in the file, and why

- **No `dumps` and no `ids`.** Neither can be checked here without inventing values: the sizes and checksums of the
  player's copy come from a dump nobody has published to Redump or No-Intro for the decrypted folder, and a decrypted
  folder has no `param.sfo` for the launcher to read an ID from. The copy is checked by the file it needs.
- **No `config` or `settings`.** The program keeps its own settings in `settings.txt` and the launcher's pages
  (display, audio, controls); they are not described to RecompLauncher yet.
- **No `prepare` step.** Nothing is built from the player's copy.
- **No keys, no decryption.** The player carries none.

## Tried, and not tried

Tried (once, on macOS 27 with an Apple Silicon Mac, by the project owner):

- Installing the release through RecompLauncher, choosing the decrypted game folder, and pressing Play. The player
  started from the folder it was given and reached the game's logos. So RecompLauncher accepts `start.program` as a path
  inside the `.app`, and `--game={input:game}` reaches the player.
- RecompLauncher's own code was read as well: a path that is a file is taken as the program, `{input:game}` is replaced
  by the chosen path as one argument, and files it downloads carry no quarantine mark.

Not tried:

- **An update through RecompLauncher** (a newer release over an installed one), its save backups, and Uninstall.
- **Which release file it picks** when a release carries both the `.zip` and the `.dmg`. Its own rule is that a disk image is
  used only when there is no zip of the same game, but the file it took in the one run above was not checked.
- Playing past the logos through RecompLauncher: how far the game itself can be played is in the README's known issues.
- Linux, Windows and Steam Deck do not apply: the program is for Apple Silicon only.

One thing seen on the way, which is not this project's: on macOS 27, a RecompLauncher library kept on an external
drive made it fail to open a `.dmg` (`hdiutil: attach failed - Permission denied`), because the drive refuses a mount point
on it. With the library on the internal drive the same install worked.
