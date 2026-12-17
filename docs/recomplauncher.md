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

The game's files are never copied into the install. The folder is read where the player has it.

## What changes when RecompLauncher starts the program

It sets `RECOMPLAUNCHER=1` and `RECOMPLAUNCHER_DATA`. Then:

- **Everything the program writes goes to `RECOMPLAUNCHER_DATA`** (`recompdata` in the game's folder): `settings.txt`,
  `savedata/` (saves and trophies), `packs/` and `plugins/` (texture packs). Without the variable the place is
  `~/.muramasa-rust/`, as before. `MURAMASA_SETTINGS` and `MURAMASA_SAVEDATA` still win over both.
- **The program never updates itself**: the launcher does not look for a newer version and its Update page says
  "RecompLauncher keeps this up to date." (`docs/updates.md` is for a copy that runs on its own.)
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

## Not tried

- Nothing here has been run **through RecompLauncher**: its Mac version is new, and this was written from its
  documentation. The file passes its JSON schema, and the code paths (`--game=`, `RECOMPLAUNCHER_DATA`, no self-update)
  are covered by tests and by running the player on its own.
- `start.program` names the player inside the `.app`, because the launcher inside it would show its window instead of
  starting the game. Whether RecompLauncher accepts a path inside an `.app` there is not confirmed.
- Linux, Windows and Steam Deck do not apply: the program is for Apple Silicon only.
