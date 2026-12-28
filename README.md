<p align="center">
  <img src="crates/launcher/assets/logo.png" alt="Muramasa Mac" width="380">
</p>

<h1 align="center">Muramasa Mac</h1>

<p align="center"><i>Muramasa Rebirth (PS Vita) running natively on Apple Silicon, from your own copy of the game</i></p>

<p align="center">
  <img src="docs/img/launcher-controls.png" alt="The Muramasa Mac launcher, on its Controls page" width="80%">
</p>

<p align="center">
  <a href="https://github.com/Alountk/muramasa-mac/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Alountk/muramasa-mac?label=release&color=c08a2a"></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-macOS%20%7C%20Apple%20Silicon-3a5a8a">
  <img alt="Requires your own copy" src="https://img.shields.io/badge/requires-your%20own%20PS%20Vita%20dump-8a3a4a">
  <img alt="Status" src="https://img.shields.io/badge/status-pre--beta-c08a2a">
  <img alt="Licence" src="https://img.shields.io/badge/licence-Apache--2.0%20%7C%20MIT-3a8a5a">
</p>

<p align="center">
  <b><a href="#getting-started">Getting started</a></b> ·
  <a href="#the-launcher">Launcher</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#saves">Saves</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#known-issues">Known issues</a> ·
  <a href="#building-from-source">Building</a> ·
  <a href="#licence">Licence</a> ·
  <a href="#faq">FAQ</a>
</p>

<p align="center">
  <a href="https://recomplauncher.com/game/muramasa-mac"><picture><source media="(prefers-color-scheme: dark)" srcset="https://recomplauncher.com/assets/press/launcher/badge-light.svg"><img alt="Get it on RecompLauncher" src="https://recomplauncher.com/assets/press/launcher/badge-dark.svg" height="48"></picture></a>
</p>

> [!NOTE]
> **Pre-beta.** The game starts, shows its logos, menus and story, plays its sound and takes a keyboard or a game controller; its saves are kept and its trophy calls are recorded. How far it can be played is not measured: fights and the later areas have not been checked against the original. See [Known issues](#known-issues), `CHANGELOG.md` for what changed and when, `ROADMAP.md` for where the work stands, and `docs/` for what has been measured.

---

**Muramasa Mac** lets you play ***Muramasa Rebirth*** (PS Vita, PCSE00240) on a Mac with Apple Silicon, from a decrypted dump of your own copy. It is not an emulator and not a fork of one: it is an independent, from-scratch runtime written in Rust. The game's ARM code is translated to AArch64 by a JIT and paced to the console's speed, while Muramasa Mac provides the system layer, the renderer, input, audio and saves. It takes no code from Project Nativ or any other emulator or recompiler.

This is a hobby project made by one person with AI assistance ([details below](#made-with-ai-assistance-)). It is not affiliated with or endorsed by Vanillaware or Sony.

> [!IMPORTANT]
> **No game files are included, and none will ever be.** This repository holds no game code, game data, firmware or anything derived from them. You need your own legally obtained, decrypted dump of *Muramasa Rebirth* (PCSE00240). See [Your game](#your-game).

## Support the people who made it

*Muramasa Rebirth* is a game by Vanillaware, a small studio. If you enjoy it here, please make sure they get paid for it: buy the game, and their newer ones, on the stores that sell them.

## Made with AI assistance 🤖

> [!IMPORTANT]
> **Muramasa Mac was built with help from AI.** Much of the code was written by **Claude**, Anthropic's AI model, under the direction of the project owner, who decides what goes in and tests every build. The full source is public, so you can see exactly what is here.

## Features

- 🍎 **Runs natively on Apple Silicon.** No console emulator: a JIT (on by default) translates the game's code, and the system layer is our own implementation of the 295 functions the game imports.
- 🪟 **A launcher** in the game's own menu style: choose the game, set the controls, display and audio, pick texture packs, see and open the save folder, then Play.
- 🎮 **Keyboard and PlayStation / Xbox controllers**, all rebindable, with the controller drawn as the game's menu draws it.
- 🖥️ **Display choices:** full screen, the screen the game opens on, window size (any whole multiple of 960 x 544), sharp text, language.
- 🔊 **Audio choices:** volume and the sound output.
- 🖼️ **Texture packs.** Optional, made by you from your own game; nothing of the game is distributed. The Graphics page manages them.
- 📸 **F12 screenshots** of the game window, saved as PNG without the system's own capture.
- 💾 **Saves, trophies and settings** kept in `~/.muramasa-mac/`, outside any game folder.
- 📦 **As a Mac application:** `Muramasa Mac.app`, with the game movable inside it so that deleting the app deletes the program and the game.
- 🔄 **Updates.** The launcher's Update page installs newer versions of the application with one click.
- 🚀 **RecompLauncher.** Every release carries `recomplauncher.json`, so [RecompLauncher](https://recomplauncher.com) can install it and start the game from your decrypted game folder (`docs/recomplauncher.md`).
- 🇪🇸 **Spanish translation** from the Muramasa Team's patch, which you download yourself (see [Spanish](#spanish)).
- 📖 **Open source**, under Apache 2.0 or MIT, written clean-room (`CLEANROOM.md`).

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/img/game-save-point.jpg" alt="Momohime at a save point on the Rokkoku Kenzan Mountain Trail"></td>
    <td width="50%"><img src="docs/img/game-fight.jpg" alt="Momohime fighting ninja in the forest"></td>
  </tr>
  <tr>
    <td align="center"><sub>A save point on the mountain trail</sub></td>
    <td align="center"><sub>Fighting ninja in the forest</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/img/game-fight-2.jpg" alt="A sword strike that splashes ink"></td>
    <td width="50%"><img src="docs/img/game-load.jpg" alt="The Load Game menu"></td>
  </tr>
  <tr>
    <td align="center"><sub>A strike, drawn in ink</sub></td>
    <td align="center"><sub>The Load Game menu</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/img/launcher-display.png" alt="The launcher's Display page"></td>
    <td width="50%"><img src="docs/img/launcher-audio.png" alt="The launcher's Audio page"></td>
  </tr>
  <tr>
    <td align="center"><sub>Launcher, Display: full screen, which screen, window size</sub></td>
    <td align="center"><sub>Launcher, Audio: volume and the sound output</sub></td>
  </tr>
</table>

<sub>The game's screenshots are from Muramasa Mac running a personal dump, taken with F12; the launcher's pages are drawn by its own picture test. The game's art belongs to Vanillaware.</sub>

## Requirements

| | |
|---|---|
| **Mac** | Apple Silicon (the JIT is AArch64 and needs `MAP_JIT`). Intel Macs are not supported. |
| **Game** | Your own copy of *Muramasa Rebirth* (PCSE00240), decrypted: the folder with `app0/`, `patch0/` and, optionally, `addcont0/` |
| **To build** | A Rust toolchain (only if you build it yourself) |

## Your game

Muramasa Mac needs the game's files from a console you own, **already decrypted**.

- **A decrypted game** (the folder with `app0/`, `patch0/` and, optionally, `addcont0/`) runs as it is.
- **The game as it comes off the console** (`app/ patch/ addcont/`) is recognised but is encrypted. This project carries no keys and no decryption. If you have a tool that decrypts it, point `MURAMASA_DECRYPT` at it (or put its path on the first line of `decrypt.txt` beside the settings): the launcher runs it as `<tool> <console folder> <output folder>` and keeps the output only if it passes the same folder check.

`cargo run --release -p player -- --check <folder>` says whether a folder has the files the player needs and executables that start with the ELF signature, without opening a window.

## Getting started

### From a release

1. Download `Muramasa-Mac-<version>-macos-arm64.zip` (or the `.dmg`) from the [latest release](https://github.com/Alountk/muramasa-mac/releases/latest) and put `Muramasa Mac.app` where you want it installed. It is not notarised: the first launch asks for confirmation.
2. Open it. On the launcher's **Game** page, **browse to your game folder**. The launcher checks it and tells you if anything is missing.
3. Press **Play**. The launcher hides while the game runs and comes back when it ends.

### With RecompLauncher

Add Muramasa Mac from [RecompLauncher](https://recomplauncher.com/game/muramasa-mac), pick your decrypted game folder when it asks, and press Play. What changes under RecompLauncher is in `docs/recomplauncher.md`.

### From source

```
cargo run --release -p launcher
```

or build the app with `scripts/bundle.sh`, which writes `dist/Muramasa Mac.app`.

Play keeps the choice (`~/.muramasa-mac/game.txt`, choosing alone does not) and starts the player, which can also run by itself with `cargo run --release -p player`. With no game kept, the player's window says so and asks to open the launcher.

## The launcher

The launcher's Game, Controls (keyboard keys and controller buttons), Display (full screen, the screen the game opens on, window size, sharp text, language), Audio (volume, the sound output), Graphics (texture packs), Update (`docs/updates.md`) and Save Folder pages edit the same settings file as the in-game menu (F1), which stays.

- **As a Mac application:** the app opens the launcher, which starts the player (both are in `Contents/MacOS`). On its Game page, "Move into the app" moves the game into the app (`Contents/Resources/game`; the original folder is deleted once the copy is checked), so that deleting the app deletes the program and the game.
- **Development** can name the files explicitly: `player <patch0/eboot.bin.elf> <app0/sce_module>`, with `MURAMASA_APP0` naming the content folders (and `MURAMASA_ADDCONT` the add-ons). The header of `crates/player/src/main.rs` lists every option.

### Spanish

Spanish is not shipped. On the launcher's Game page "Add Spanish" installs (and `scripts/install-spanish.sh` does the same from a terminal, with `xdelta3`, from the folder the 7z unpacks to, so unpack it first) the Muramasa Team's translation (their page: https://tradusquare.es/proyectos/muramasa-rebirth/; romhacking and graphics by Darkshadow3582 and FluffyRacoon, translation by FluffyRacoon and Darkshadow3582, proofreading by Darkshadow3582) from the 7z of the patch you download yourself: "Add Spanish" asks for that file as it is, and the page's link is on the Game page. The result is checked against the patch's own checksum and written beside the settings.

## Making a texture pack

A pack replaces the game's pictures with larger or redrawn ones of your own. It is made from your own game, on your Mac,
and is never shared or distributed. The game has to be played first: a picture can only be taken while the game draws it.

1. **Turn saving on.** Either:
   - in the launcher, **Graphics → Save the game's pictures → On**; or
   - in RecompLauncher, on the game's page, **Save the game's pictures → On**.
2. **Play** the parts you want to improve (menus, a fight, the title), then turn saving off. The pictures are in
   `texture-dump`:
   - launcher: `~/.muramasa-mac/texture-dump`
   - RecompLauncher: `~/RecompLauncher/muramasa-mac/recompdata/texture-dump` (or wherever RecompLauncher keeps the game)
3. **Make your versions.** Enlarge or redraw the PNGs with an upscaler, an image editor or an AI agent (there is a
   ready prompt in [`docs/texture-packs.md`](docs/texture-packs.md)). Keep each file's name.
4. **Open the texture studio:** in the launcher, **Graphics → Texture studio**. **Open** shows the launcher's own
   dump; **Other folder...** is for any other, such as RecompLauncher's (in the dialog, press `Cmd+Shift+G` and paste
   the path).
5. **Try them.** Pick a picture, **Use my picture…**, and choose your version. The red rectangles show the parts the
   game draws. **Switch off**, **Undo** and **Remove mine** take it back.
6. **Make the pack** with the button of that name: `studio-pack.muratex`, in the dump folder.
7. **Play with it.**
   - Launcher: **Graphics → Add texture pack**, choose the file, and select it under **Textures**.
   - RecompLauncher: choose the file as the optional texture pack in the game's setup.

Without the window, `pngpack <folder of your pictures> <name>.muratex` (inside the app, `Contents/MacOS`) does steps
4 to 6. Details: [`docs/texture-packs.md`](docs/texture-packs.md).

## Controls

Keyboard, or a PlayStation or Xbox controller. The launcher's **Controls** page draws the controller you have connected (a PlayStation's when none) and lights the buttons of the action under the pointer; click a box, then press the key or the button it should have.

| Key | What it does |
|---|---|
| **F1** (or the controller's Start and Select together) | Opens the settings menu, where the controls can also be changed |
| **F11** | Full screen |
| **F12** | Saves a screenshot of the game window in `~/.muramasa-mac/screenshots/` |

The first lines of `crates/player/src/main.rs` list every option and `MURAMASA_*` variable.

## Saves

Saves, trophies and settings live in `~/.muramasa-mac/`, outside any game folder, so deleting the app or moving the game never touches them. Under RecompLauncher they live in the `recompdata` folder it gives the program. The launcher's **Save Folder** page opens the folder.

## How it works

The approach is to implement, in Rust, the system API the game itself imports (295 functions across 33 libraries, 67 of them `sceGxm`) rather than recompiling Sony's own libraries. The reasons are total freedom from other projects' licences and designs, control over quality and performance, and learning how the whole stack works.

## Known issues

- **Pre-beta.** How far the game can be played has not been measured: fights and the later areas have not been checked against the original.
- **Trophies** are recorded when the game calls for them; an unlock has not been seen in real play.
- **Apple Silicon only.** There is no Intel build.
- **Not notarised.** The first launch of the app asks for confirmation.
- **RecompLauncher** was tried once, to the game's logos. Updating through it has not been tried; see `docs/recomplauncher.md`.

Found something else? Open an [issue](https://github.com/Alountk/muramasa-mac/issues).

## Building from source

```
cargo build --release
cargo test
scripts/bundle.sh          # dist/Muramasa Mac.app
scripts/make-zip.sh        # the release zip, with recomplauncher.json beside the app
scripts/make-dmg.sh        # a disk image for people who download by hand
```

### Repository layout

- `crates/gxp`: reader for the game's GXP shader programs (see `docs/gxp-programs.md`).
- `crates/sce`: reader for the game executable's module information and import table (33 libraries, 295 functions). Its test against the real executable skips when `game/eboot.bin.elf` is absent.
- `crates/loader`: guest memory and the loader: maps a module's segments, applies relocations, lists the import stubs.
- `crates/kernel`: the system layer, our own implementations of the functions the game imports from the console's operating system; the `run` example executes the game's code against it.
- `crates/cpu`: interpreter for the game's ARM code, written from the ARM Architecture Reference Manual. `cargo run --release -p kernel --example run -- game/eboot.bin.elf` runs your own executable from its entry point and stops at the first unmodelled instruction or imported call.
- `crates/bench`: headless graphics bench (`wgpu`, Metal on macOS) that renders a texture through a candidate WGSL shader and returns the pixels, to compare shader translations with reference images. Its tests need GPU access; without an adapter they skip.
- `crates/jit`: executable memory (`MAP_JIT`, Apple Silicon only) and the block translator from Thumb to AArch64, on by default (`MURAMASA_JIT=0` turns it off; `docs/decisions/0002-jit.md`).
- `crates/render`: software renderer for the draws the kernel records; the reference the GPU output is compared with.
- `crates/gpu`: the GPU backend (wgpu, Metal on macOS) that draws a prepared scene at any whole multiple of 960 x 544.
- `crates/player`: runs the game in a window (wgpu), with the keyboard or a game controller, the settings menu, the screen shown when there is no game, and the game's audio played on the Mac's default device.
- `crates/launcher`: the launcher application.
- `crates/atrac9`: decoder for ATRAC9, the codec of the game's sounds; a port of LibAtrac9 (MIT), bit-exact against it on the 2375 ATRAC9 files of `NinPri.cpk` (checked offline, `crates/atrac9/tools/README.md`).

## FAQ

**Does it include the game?**
No, and it never will. You bring your own legally obtained, decrypted dump.

**Does it decrypt the game for me?**
No. This project carries no keys and no decryption. A game as it comes off the console is recognised and reported as encrypted; decrypting it is up to you.

**Does it run on an Intel Mac, Windows or Linux?**
No. The JIT translates to AArch64 and needs Apple Silicon's `MAP_JIT`.

**Is it an emulator? Is it based on Project Nativ?**
It is written from scratch and takes no code from Nativ or any other emulator or recompiler (`CLEANROOM.md`).

**Where are my saves?**
In `~/.muramasa-mac/savedata`, or in `recompdata/savedata` under RecompLauncher. They are not part of the app, so updating or deleting it does not touch them.

**How do I take a screenshot?**
Press **F12** in the game. The PNG goes to `~/.muramasa-mac/screenshots/`.

**Can I use a texture pack?**
Yes, on the launcher's Graphics page, or, with RecompLauncher, by picking the `.muratex` file next to your game folder.
Packs are made from your own game on your machine and are never distributed.

**How do I make a texture pack?**
Step by step in [Making a texture pack](#making-a-texture-pack).

**It used to keep its files in `~/.muramasa-rust`.**
The folder is now `~/.muramasa-mac`. `CHANGELOG.md` has the one-line move.

## Credits

- ***Muramasa Rebirth*** is a game by **Vanillaware**. Buy it to support them.
- The menus' brush lettering uses **Yuji Boku** (SIL Open Font License, included).
- The ATRAC9 decoder is a port of **LibAtrac9** (MIT).
- The optional Spanish translation is the **Muramasa Team's** patch, which players download themselves; it is not included.
- **[RecompLauncher](https://recomplauncher.com)** installs and starts it for players who use it.
- Written in **Rust**, with **wgpu** for graphics.

## Licence

Licensed under either of Apache License 2.0 (`LICENSE-APACHE`) or MIT (`LICENSE-MIT`) at your option. Contributions are accepted under the same terms. To keep that promise, read `CLEANROOM.md` before writing code.

## Legal

Muramasa Mac is an independent project, not affiliated with or endorsed by Vanillaware or Sony. *Muramasa Rebirth*, its art and its names belong to their owners. This repository contains no game files, keys or firmware, and it asks you to use only a copy you legally own.
