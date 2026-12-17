<h1 align="center">Muramasa Mac</h1>

<p align="center"><i>Muramasa Rebirth (PS Vita) running natively on Apple Silicon, from your own copy of the game</i></p>

<p align="center">
  <img src="docs/img/launcher-controls.png" alt="The Muramasa Mac launcher, on its Controls page" width="80%">
</p>

<p align="center">
  <a href="https://recomplauncher.com"><picture><source media="(prefers-color-scheme: dark)" srcset="https://recomplauncher.com/assets/press/launcher/badge-light.svg"><img alt="Get it on RecompLauncher" src="https://recomplauncher.com/assets/press/launcher/badge-dark.svg" height="48"></picture></a>
</p>

<p align="center">
  <img alt="Platform" src="https://img.shields.io/badge/platform-macOS%20%7C%20Apple%20Silicon-3a5a8a">
  <img alt="Requires your own copy" src="https://img.shields.io/badge/requires-your%20own%20game%20copy-8a3a4a">
  <img alt="Status" src="https://img.shields.io/badge/status-pre--beta-c08a2a">
  <img alt="Licence" src="https://img.shields.io/badge/licence-Apache--2.0%20%7C%20MIT-3a8a5a">
</p>

<p align="center">
  <b><a href="#getting-started">Getting started</a></b> ·
  <a href="#the-launcher">Launcher</a> ·
  <a href="#controls">Controls</a> ·
  <a href="#features">Features</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#layout">Layout</a> ·
  <a href="#licence">Licence</a>
</p>

---

**Muramasa Mac** runs *Muramasa Rebirth* (PS Vita, PCSE00240) on a Mac with Apple Silicon, from your own copy of the game. It is an independent, from-scratch runtime written in Rust: it is not a fork of, and takes no code from, Project Nativ or any other emulator or recompiler. It is a hobby project, made with AI assistance ([details below](#made-with-ai-assistance)), and is not affiliated with or endorsed by Vanillaware or Sony.

> [!NOTE]
> **Pre-beta.** The game starts, shows its logos, menus and story, plays its sound and takes a keyboard or a game controller; its saves are kept and its trophy calls are recorded (an unlock has not been seen in real play); it paces itself to the console's speed on an Apple Silicon Mac. How far it can be played is not measured: fights and the later areas have not been checked against the original. See `CHANGELOG.md` for what changed and when, `ROADMAP.md` for where the work stands, and `docs/` for what has been measured.

> [!IMPORTANT]
> **No game files are included, and none will ever be.** This repository holds no game code, game data, firmware or anything derived from them. You bring your own legally obtained copy.

## Support the people who made it

*Muramasa Rebirth* is a game by Vanillaware. If you enjoy it here, make sure they get paid for it: buy the game, and their newer ones, on the stores that sell them.

## Features

- **Runs natively on Apple Silicon.** The game's ARM code is translated to AArch64 by a JIT (on by default) and paced to the console's speed; the system layer is our own implementation of the 295 functions the game imports.
- **A launcher** in the game's own menu style: choose the game, set the controls, display and audio, see and open the save folder, then Play.
- **Keyboard and PlayStation / Xbox controllers**, all rebindable, with the controller drawn as the game's menu draws it.
- **Display choices:** full screen, the screen the game opens on, window size (any whole multiple of 960 x 544), sharp text, language.
- **Audio choices:** volume and the sound output.
- **Saves, trophies and settings** kept in `~/.muramasa-mac/`, outside any game folder.
- **As a Mac application:** `Muramasa Mac.app`, with the game movable inside it so that deleting the app deletes the program and the game (saves, trophies and settings stay in `~/.muramasa-mac/`).
- **RecompLauncher:** every release carries `recomplauncher.json`, so [RecompLauncher](https://recomplauncher.com) can install it and start the game from your decrypted game folder (`docs/recomplauncher.md`).
- **Spanish translation** from the Muramasa Team's patch, which you download yourself (see [Spanish](#spanish)).

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/img/launcher-display.png" alt="The launcher's Display page"></td>
    <td width="50%"><img src="docs/img/launcher-audio.png" alt="The launcher's Audio page"></td>
  </tr>
  <tr>
    <td align="center"><sub>Display: full screen, which screen, window size</sub></td>
    <td align="center"><sub>Audio: volume and the sound output</sub></td>
  </tr>
</table>

<sub>The launcher's pages as drawn by its own picture test. The game's art belongs to Vanillaware.</sub>

## Requirements

| | |
|---|---|
| **Mac** | Apple Silicon (the JIT is AArch64 and needs `MAP_JIT`) |
| **Toolchain** | A Rust toolchain, to build it |
| **Game** | Your own copy of *Muramasa Rebirth* (PCSE00240), decrypted: the folder with `app0/`, `patch0/` and, optionally, `addcont0/` |

## Getting started

1. **Build and open the launcher:**
   ```
   cargo run --release -p launcher
   ```
   or build the app with `scripts/bundle.sh`, which writes `dist/Muramasa Mac.app`. Put it where you want it installed. It is not notarised: the first launch asks for confirmation.
2. On the **Game** page, **browse to your game folder**. The launcher checks it and tells you if anything is missing.
3. Press **Play**. The launcher hides while the game runs and comes back when it ends.

Play keeps the choice (`~/.muramasa-mac/game.txt`, choosing alone does not) and starts the player, which later runs by itself with `cargo run --release -p player`. With no game kept, the player's window says so and asks to open the launcher.

## The launcher

The launcher's Controls (keyboard keys and controller buttons), Display (full screen, the screen the game opens on, window size, sharp text, language), Audio (volume, the sound output), Graphics (texture packs), Update (newer versions of the application, `docs/updates.md`) and Save Folder pages edit the same settings file as the in-game menu (F1), which stays. `cargo run --release -p player -- --check <folder>` says whether a folder has the files the player needs and
executables that start with the ELF signature, without opening a window (it does not parse them).

- **A decrypted game** (the folder with `app0/`, `patch0/` and, optionally, `addcont0/`) runs as it is.
- **The game as it comes off the console** (`app/ patch/ addcont/`) is recognised but is encrypted. This project
  carries no keys and no decryption. If you have a tool that decrypts it, point `MURAMASA_DECRYPT` at it (or put its
  path on the first line of `decrypt.txt` beside the settings): the launcher runs it as
  `<tool> <console folder> <output folder>` and keeps the output only if it passes that same folder check.
- **As a Mac application:** `scripts/bundle.sh` builds `dist/Muramasa Mac.app`. Put it where you want it installed.
  The app opens the launcher, which starts the player (both are in `Contents/MacOS`). On its Game page, "Move into the app" moves the game into the app (`Contents/Resources/game`; the original
  folder is deleted once the copy is checked), so that deleting the app deletes the program and the game. The app is
  not notarised: the first launch asks for confirmation.
- **Saves, trophies and settings** live in `~/.muramasa-mac/`, outside any game folder.

Development can name the files explicitly: `player <patch0/eboot.bin.elf> <app0/sce_module>`, with `MURAMASA_APP0`
naming the content folders (and `MURAMASA_ADDCONT` the add-ons). Omitting the second argument looks for `modules`
beside the executable. The header of `crates/player/src/main.rs` lists every option.

### Spanish

Spanish is not shipped. On the launcher's Game page "Add Spanish" installs (and `scripts/install-spanish.sh` does the same from a terminal, with `xdelta3`, from the folder the 7z unpacks to, so unpack it first) the Muramasa Team's translation (their page: https://tradusquare.es/proyectos/muramasa-rebirth/; romhacking and graphics by Darkshadow3582 and FluffyRacoon, translation by FluffyRacoon and Darkshadow3582, proofreading by Darkshadow3582) from the 7z of the patch you download yourself: "Add Spanish" asks for that file as it is, and the page's link is on the Game page.
The result is checked against the patch's own checksum and written beside the settings.

## Controls

Keyboard, or a PlayStation or Xbox controller. The launcher's **Controls** page draws the controller you have connected (a PlayStation's when none) and lights the buttons of the action under the pointer; click a box, then press the key or the button it should have. In the game, F1 (or the controller's Start and Select together) opens the settings menu, where the controls can also be changed. The first lines of `crates/player/src/main.rs` list every option and `MURAMASA_*` variable. **F12** saves a screenshot of the game window in `~/.muramasa-mac/screenshots/`, with no need for the system's own capture.

## Made with AI assistance

Much of the code was written with **Claude**, Anthropic's AI model, under the direction of the project owner, who decides what goes in and tests every build. The full source is public.

## How it works

Total freedom from other projects' licences and designs, control over quality and performance, and learning how the
whole stack works. The approach is to implement, in Rust, the system API the game itself imports (295 functions
across 33 libraries, 67 of them `sceGxm`) rather than recompiling Sony's own libraries.

## Layout

- `crates/gxp`: reader for the game's GXP shader programs (see `docs/gxp-programs.md`).
- `crates/sce`: reader for the game executable's module information and import table (33 libraries, 295
  functions). Its test against the real executable skips when `game/eboot.bin.elf` is absent.
- `crates/loader`: guest memory and the loader: maps a module's segments, applies relocations, lists the import stubs.
- `crates/kernel`: the system layer, our own implementations of the functions the game imports from the console's operating system (memory blocks so far); the `run` example executes the game's code against it.
- `crates/cpu`: interpreter for the game's ARM code, written from the ARM Architecture Reference Manual; 16-bit Thumb plus the 32-bit branches, immediate and shifted-register data processing single loads and stores, multiple and paired transfers and table branches so far. `cargo run --release -p kernel --example run -- game/eboot.bin.elf` runs your own executable from its entry point and stops at the first unmodelled instruction or imported call.
- `crates/bench`: headless graphics bench (`wgpu`, Metal on macOS) that renders a texture through a candidate WGSL
  shader and returns the pixels, to compare shader translations with reference images. Its tests need GPU access;
  without an adapter they skip.
- `crates/jit`: executable memory (`MAP_JIT`, Apple Silicon only) and the block translator from Thumb to AArch64,
  on by default (`MURAMASA_JIT=0` turns it off; `docs/decisions/0002-jit.md`).
- `crates/render`: software renderer for the draws the kernel records; the reference the GPU output is compared with.
- `crates/gpu`: the GPU backend (wgpu, Metal on macOS) that draws a prepared scene at any whole multiple of 960 x 544.
- `crates/player`: runs the game in a window (wgpu), with the keyboard or a game controller, the settings menu, the
  screen shown when there is no game, and the game's audio played on the Mac's default device.
- `crates/atrac9`: decoder for ATRAC9, the codec of the game's sounds; a port of LibAtrac9 (MIT), bit-exact against it
  on the 2375 ATRAC9 files of `NinPri.cpk` (checked offline, `crates/atrac9/tools/README.md`).

## Licence

Licensed under either of Apache License 2.0 (`LICENSE-APACHE`) or MIT (`LICENSE-MIT`) at your option.
Contributions are accepted under the same terms. To keep that promise, read `CLEANROOM.md` before writing code.
