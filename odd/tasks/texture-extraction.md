# Texture extraction for player-made packs
Objective: let a player get the pictures of their own game out, so they can upscale them and make their own `.muratex`.
Branch: texture-dump. Delivery: ask-on-risk. Test runner: `cargo test --workspace`.

## Specs
- S1: "podriamos crear la herramienta de extraccion de texturas, no? así ayudariamos a la gente y podriamos hacer el siguiente step del readme."
- S2: The player writes each texture the game draws, once, as `<hash>_<w>x<h>.png` in a folder the player names, where `<hash>` is the fingerprint the pack lookup uses (16 hex digits) and the picture is the game's own, not the sharpened or replaced one. Off by default; nothing changes without the option.
- S3: A file already there is never rewritten; a folder or file that cannot be written is said once on stderr and the game goes on.
- S4: Nothing extracted goes into the repository, the app or a release; it stays in the folder the player named.
- S5 (later): turn the upscaled pictures back into `<hash>_<w>x<h>_<W>x<H>.rgba` and pack them (`texpack`).
- S6 (later): README section and a prompt for an agent, once S2-S5 exist.
- S7 (later, see memory project-muramasa-texture-generator): parts switchable one by one; per-sheet recipes.

## Tasks
- T1 (S2-S4): `render::dump_textures_to(dir)` and the player's `--dump-textures=<dir>`. Inline. Done: RED then GREEN (`crates/render/tests/texture_dump.rs`); real run: 56 pictures in a minute, 11 match names in the author's pack. Commit: this PR.
- T2 (S5): PNG folder back to a pack: `provision::texpack::pack_pngs` and the `pngpack` example. Inline. Done: RED then GREEN; real chain run (47 pictures dumped, doubled with `sips`, packed 16.8 MB, player unpacked all 47). Commit: this PR.
- T3 (S6): README and prompt. Pending.

## Log
- L1 (2026-12-21): "no veo la seccion de addons en recomplauncher. bueno dejemos eso para más adelante. Podríamos crear la herramienta de extraccion de texturas, no? así ayudariamos a la gente y podriamos hacer el siguiente step del readme."
- 2026-12-21 finding: a texture's identity is the fingerprint of its bytes in the game's memory at draw time (`render/src/texture.rs` `decode`), so it cannot be known without running the game: extraction is done by the player while playing, and covers only the textures the session draws. Not measured: how many pictures or how many GB a full playthrough gives.
