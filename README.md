# muramasa-rust

An independent, from-scratch runtime for running *Muramasa Rebirth* (PS Vita, PCSE00240) natively on Apple
Silicon. It is not a fork of, and takes no code from, Project Nativ or any other emulator or recompiler.

Status: **investigation**. Nothing runs yet. See `docs/` for what has been measured.

## Nothing of the game ships

This repository holds no game code, game data, firmware or anything derived from them, and never will. You bring
your own legally obtained copy.

## Why it exists

Total freedom from other projects' licences and designs, control over quality and performance, and learning how the
whole stack works. The approach is to implement, in Rust, the system API the game itself imports (295 functions
across 33 libraries, 67 of them `sceGxm`) rather than recompiling Sony's own libraries.

## Licence

Licensed under either of Apache License 2.0 (`LICENSE-APACHE`) or MIT (`LICENSE-MIT`) at your option.
Contributions are accepted under the same terms. To keep that promise, read `CLEANROOM.md` before writing code.
