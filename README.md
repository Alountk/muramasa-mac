# muramasa-mac

An independent, from-scratch runtime for running *Muramasa Rebirth* (PS Vita, PCSE00240) natively on Apple
Silicon. It is not a fork of, and takes no code from, Project Nativ or any other emulator or recompiler.

The folders `~/.muramasa-rust/` (settings, saves, translation) keep their old name so that nothing already saved is lost. The earlier study with Project Nativ lives in the private repository `muramasa-nativ-mac`.

Status: **investigation**. Nothing runs yet. See `docs/` for what has been measured. See `ROADMAP.md` for the proposed path to a running game.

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
- `crates/jit`: executable memory for the AArch64 code the recompiler generates (`MAP_JIT`, Apple Silicon only).
- `crates/render`: software renderer for the draws the kernel records; the reference the GPU output is compared with.
- `crates/gpu`: the GPU backend (wgpu, Metal on macOS) that draws a prepared scene at any whole multiple of 960 x 544.
- `crates/player`: runs the game in a window, with the keyboard as the controller and the game's audio output played
  on the Mac's default device.
- `crates/atrac9`: decoder for ATRAC9, the codec of the game's sounds; a port of LibAtrac9 (MIT), bit-exact against it
  on the 2375 ATRAC9 files of `NinPri.cpk` (checked offline, `crates/atrac9/tools/README.md`).

## Licence

Licensed under either of Apache License 2.0 (`LICENSE-APACHE`) or MIT (`LICENSE-MIT`) at your option.
Contributions are accepted under the same terms. To keep that promise, read `CLEANROOM.md` before writing code.
