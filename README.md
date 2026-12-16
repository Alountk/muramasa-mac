# muramasa-mac

An independent, from-scratch runtime for running *Muramasa Rebirth* (PS Vita, PCSE00240) natively on Apple
Silicon. It is not a fork of, and takes no code from, Project Nativ or any other emulator or recompiler.

The folders `~/.muramasa-rust/` (settings, saves, translation) keep their old name so that nothing already saved is lost. The earlier study with Project Nativ lives in the private repository `muramasa-nativ-mac`.

Status: **pre-beta**. The game starts, shows its logos, menus and story, plays its sound and takes a keyboard or a
game controller; its saves are kept and its trophy calls are recorded (an unlock has not been seen in real play); it paces itself to the console's speed on an Apple Silicon Mac. How
far it can be played is not measured: fights and the later areas have not been checked against the original. See
`CHANGELOG.md` for what changed and when, `ROADMAP.md` for where the work stands, and `docs/` for what has been
measured.

## Running it

You need your own copy of the game, and a Rust toolchain.

```
cargo run --release -p launcher
```

The launcher is Muramasa Mac's window: choose the game on its Game page and press Play. Its Controls (keyboard keys and controller buttons), Display (full screen, the screen the game opens on, window size, sharp text, language), Audio (volume, the sound output) and Save Folder pages edit the same settings file as the in-game menu (F1), which stays. Play keeps the choice
(`~/.muramasa-rust/game.txt`, choosing alone does not) and starts the player, which later runs by itself with
`cargo run --release -p player`. With no game kept, the player's window says so and asks to open the launcher. `cargo run --release -p player -- --check <folder>` says whether a folder has the files the player needs and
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
- **Saves, trophies and settings** live in `~/.muramasa-rust/`, outside any game folder.
- **Controls:** keyboard or a PlayStation or Xbox controller; F1 (or the controller's Start and Select together) opens
  the settings menu, where the controls can be changed. The first lines of `crates/player/src/main.rs` list every
  option and `MURAMASA_*` variable.
- **Spanish** is not shipped: on the launcher's Game page "Add Spanish" installs (and `scripts/install-spanish.sh` does the same from a terminal, with `xdelta3`, from the folder the 7z unpacks to, so unpack it first) the Muramasa Team's translation (their page: https://tradusquare.es/proyectos/muramasa-rebirth/; romhacking and graphics by Darkshadow3582 and FluffyRacoon, translation by FluffyRacoon and Darkshadow3582, proofreading by Darkshadow3582) from the 7z of the patch you download yourself: "Add Spanish" asks for that file as it is, and the page's link is on the Game page.
  The result is checked against the patch's own checksum and written beside the settings.

Development can name the files explicitly: `player <patch0/eboot.bin.elf> <app0/sce_module>`, with `MURAMASA_APP0`
naming the content folders (and `MURAMASA_ADDCONT` the add-ons). Omitting the second argument looks for `modules`
beside the executable. The header of `crates/player/src/main.rs` lists every option.

## Nothing of the game ships

This repository holds no game code, game data, firmware or anything derived from them, and never will. You bring
your own legally obtained copy.

## Why it exists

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
