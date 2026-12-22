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

It sets `RECOMPLAUNCHER=1` and `RECOMPLAUNCHER_DATA` (and, when it knows them, `RECOMPLAUNCHER_MODE` and `RECOMPLAUNCHER_PAD`). Then:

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
- **A log of each run** goes to `logs/player-<time>.log` in the data folder, the last 5 kept, so a problem report has
  something to send. Only under RecompLauncher: started on its own the player prints to the terminal as before.
- **`RECOMPLAUNCHER_MODE=bigpicture`** opens the game full screen for that session (it is not saved as the player's
  choice); `desktop`, or no value, changes nothing.
- **`RECOMPLAUNCHER_PAD=xbox` or `playstation`** is the controller the controls screen draws until a pad is connected
  or used.
- **Settings on the game's page** (`config` and `settings` in `recomplauncher.json`): volume, full screen, resolution,
  sharp text, language and saving the game's pictures (`dump_textures`, off), written to `settings.txt` in the data folder, the file the player reads and keeps. The
  launcher's own pages (screen, sound output, controls) are not there; the player's menu (F1) has them.
- **`--game=<folder>`** is also an option of the player for anything else that starts it: the folder is played and not
  remembered. If it is not a game the player can run it says why on stderr and exits with code `3`, which
  `recomplauncher.json` turns into a message.

Without these, nothing changes: the player and the launcher behave as before.

## What is not in the file, and why

- **No `dumps` and no `ids`.** Neither can be checked here without inventing values: the sizes and checksums of the
  player's copy come from a dump nobody has published to Redump or No-Intro for the decrypted folder, and a decrypted
  folder has no `param.sfo` for the launcher to read an ID from. The copy is checked by the file it needs.
- **No settings for the screen, the sound output or the controls.** They are chosen by device name or by key, which a
  fixed list of choices cannot say; the player's menu (F1) has them.
- **No VPK input, and the controllers are read by `gilrs`, not SDL.** Both are standards RecompLauncher lists and are
  not done yet.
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

- **The settings page and `RECOMPLAUNCHER_MODE` / `RECOMPLAUNCHER_PAD` inside RecompLauncher.** The keys and values are
  checked by a test against what the player reads, the log was checked by running the player with
  `RECOMPLAUNCHER=1` (seven runs, five logs kept), and the file passes the schema; what RecompLauncher shows was not
  looked at, and neither was the full screen start.

- **An update through RecompLauncher** (a newer release over an installed one), its save backups, and Uninstall.
- **Which release file it picks** when a release carries both the `.zip` and the `.dmg`. Its own rule is that a disk image is
  used only when there is no zip of the same game, but the file it took in the one run above was not checked.
- Playing past the logos through RecompLauncher: how far the game itself can be played is in the README's known issues.
- Linux, Windows and Steam Deck do not apply: the program is for Apple Silicon only.

One thing seen on the way, which is not this project's: on macOS 27, a RecompLauncher library kept on an external
drive made it fail to open a `.dmg` (`hdiutil: attach failed - Permission denied`), because the drive refuses a mount point
on it. With the library on the internal drive the same install worked.
