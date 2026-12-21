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

- S8: "los recuadros invisibles que ocupan": for each dumped picture, the rectangles of it the game actually samples (the sprites inside a sheet), found while the game runs; only what the session reaches is known.
- S9: A separate app, `texture studio` ("una app para gestionar todo esto"), in the style of OpenCrown's Custom Sprite editor: it shows each texture with those rectangles over it, the original beside the player's own version.
- S10: "tener los originales eh ir sustituyendo sin miedo de poder echar hacia atras": the originals are never changed; a substitution can be switched off or removed by itself, one at a time.
- S11: The app is built like the launcher (`winit`, `softbuffer`, the `paint` crate); no new GUI framework. Nothing it reads or writes leaves the player's machine.

## Tasks
- T1 (S2-S4): `render::dump_textures_to(dir)` and the player's `--dump-textures=<dir>`. Inline. Done: RED then GREEN (`crates/render/tests/texture_dump.rs`); real run: 56 pictures in a minute, 11 match names in the author's pack. Commit: this PR.
- T2 (S5): PNG folder back to a pack: `provision::texpack::pack_pngs` and the `pngpack` example. Inline. Done: RED then GREEN; real chain run (47 pictures dumped, doubled with `sips`, packed 16.8 MB, player unpacked all 47). Commit: this PR.
- T3 (S6): README FAQ entry and `docs/texture-packs.md` "Making a pack, start to end" with an agent prompt. Done; the prompt was not run with an agent.
- T4 (S8): the dump also records, per picture, the rectangles of it that the game draws. Done: `dump::region` + `texture::known_fingerprint`; `uv` is normalised 0..1 (a real minute of play wrote 52 pictures and 52 `.regions`, one to eleven zones each). Sidecar format: `<hash>_<w>x<h>.regions`, a rectangle a line.
- T5a (S10): `crates/studio` core, no window: lists the dump's pictures with their zones, adopts the player's version (`mine/`), switches it off (`mine/off/`) and on, removes it, builds the pack from what is in use. The originals are never written. Done: 4 tests (`cargo test -p studio`). Adopting over a version, or removing one, puts the old one in `mine/previous/`; `undo` swaps it back.
- T5b (S9, S11): the window (`winit` + `softbuffer` + `paint`): sheet list, picture with its zones over it, original beside the player's version, buttons for adopt / off / on / remove / build. Done: `texture-studio [folder]` (`crates/studio/src/main.rs`, `view.rs`): list with zone counts, the game's picture with red zones beside yours, buttons Use my picture / Switch off|on / Undo / Remove mine / Make the pack (`<folder>/studio-pack.muratex`). 9 tests; the window ran 5 s on a real dump without errors; a rendered frame was looked at. Not tried by hand: clicking, the file dialog, scrolling, a Retina screen.

## Log
- L1 (2026-12-21): "no veo la seccion de addons en recomplauncher. bueno dejemos eso para más adelante. Podríamos crear la herramienta de extraccion de texturas, no? así ayudariamos a la gente y podriamos hacer el siguiente step del readme."
- 2026-12-21 finding: a texture's identity is the fingerprint of its bytes in the game's memory at draw time (`render/src/texture.rs` `decode`), so it cannot be known without running the game: extraction is done by the player while playing, and covers only the textures the session draws. Not measured: how many pictures or how many GB a full playthrough gives.
- L2 (2026-12-21): "despues de mergear me gustaria crear una app para gestionar todo esto, donde se puedan ver las texturas y los recuadros invisibles que ocupan (parecido a lo que tenemos en opencrown), donde puedan gestionar esto tener los originales eh ir sustituyendo sin miedo de poder echar hacia atras." Confirmed by the user: the rectangles are the zones of each sheet the game draws, to know which part of a sheet is which sprite.
- 2026-12-21 finding (for T4): `render::prepare_scene` (`crates/render/src/lib.rs`, around the `texture::decode(w, memory)` call) knows, per draw, the texture (`decoded` by descriptor words) and every vertex's `uv` (already times the program's scale, so the draw's rectangle in the texture is the min/max of its vertices' `uv`, when the draw samples). The fingerprint is inside `texture::decode`'s per-thread cache (`Cache.entries[words].fingerprint`), so the regions can be recorded by asking that cache for the fingerprint right after the decode, on the same thread. Not yet checked: whether `uv` is normalised 0..1 or in texels, and how many rectangles a session gives (many draws share one; they would be merged).
- 2026-12-21 finding (for T5): the launcher is `winit` + `softbuffer` + the `paint` crate, about 5000 lines; the studio can be another binary of the workspace on the same base. OpenCrown's Custom Sprite editor (`port/tools/custom_sprite`) is the model: it reads the art from the dump, you edit in your own paint program, and an install step puts the result in place.
