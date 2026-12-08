# render-targets: draw the scenes that feed textures

Objective: menus, title and logos compose their picture from offscreen scenes; draw those first. Branch: feat/render-targets (not started). Delivery: ask-on-risk. Test runner: `cargo test --workspace`.

## Specs
- S1 (user, 2026-12-08, verbatim): "la siguiente iteracion es que se viera toda la presentacion bien y los menus correctamente, son partes que se van a utilizar constantemente"
- S2 (user, verbatim): "comparado con el de nativ aqui va directamente a muramasa, no pasa por el selector de muramasa o los dlcs"
- S3 (measured, reference replay of captures frame_227/1435/1665/1920/2065 under dump/decrypted/PCSE00240/recomp/captures): a presented scene can sample a colour target another scene rendered (texture address 0x22c00000 = target of scene 9, 960x544, stride 1024; the menu strips use rows 47..143 of it). We draw only the presented scene, so those textures read empty memory.
- S4 (assumption): the first three draws of each scene (vertex program 0x8142580c, fragment program 0x81425728, four +-1 vertices, no blend) are clears of the target, not stencil passes; check their fragment uniforms before relying on it.
- S5 (measured): the selector screen ("Play Muramasa Rebirth" / "Genroku Legends", frame 227) appears in the reference before the Aksys logo; ours goes straight to it. Nothing in `crates/` answers the add-on content calls (`sceAppUtil` add-on mount/info); `dump/own/addcont/PCSE00240/` holds four packs.

## Tasks
- T1 (S3): kernel records, per ended scene, its colour surface with its draws, latest per data address. `sceGxmColorSurfaceInit` writes the format at word 1 and width, height, stride and data at words 3..6 (the format is not kept yet). Route: inline. Done in PR #84 (`Draws::target_scene`), test `a_scene_is_kept_under_the_colour_buffer_it_drew_into_when_asked`.
- T2 (S3): render prepares the scenes that feed a texture first and uses their picture as the texture (recursion with a depth limit, never the scene itself). Route: inline. Done in PR #84 (`prepare_scene_with`); the player paints them with the CPU for now (3.4-4.1 ms to prepare a scene in the scripted session).
- T3 (S4): clears of the target. Measured with the reference replay of frame_1435 (draws 325-327 of the last scene): 325 writes red only, 327 (a triangle) leaves the target black, so they are clears; for a display scene that starts black and for an offscreen target that starts transparent they change nothing yet. Not needed for now.
- T4 (S5): add-on content and the selector. Done: the game opens `addcont0:OBOROMURAMASAPK<N>/NinPriPack<N>.cpk` itself (no `sceAppUtil` call needed); mounting the decrypted add-ons (`MURAMASA_ADDCONT`) makes the selector appear after the logos, as in the reference.
- T5: compare each reference capture with our scene (title "Please press X", title menu Begin/Back, Vanillaware emblem, Select Play Style, character page).

## Log
- L1 2026-12-08 (user): "la siguiente iteracion es que se viera toda la presentacion bien y los menus correctamente, son partes que se van a utilizar constantemente, si necesitas que hagamos pruebas con nativ para ver que falla solo dimelo"
- L2 2026-12-08 (user): "de momento con esto creo que tenemos para trabajar" (after the F12 captures listed in S3, plus 665, 2309, 2747, 2941, 3225, 3445 not yet looked at).
- L3: PR #82 merged: clip-space title strips (vertex program 0x81428600). Reference tooling: gfxreplay built from the recipe in Engram topic muramasa-rust/replay-oracle.
- L4 2026-12-08: with T1+T2 the Vanillaware emblem and the CRIWARE logo appear. The title ("Please press X", frame_1435) still differs: the koi is yellow and in the top-left corner instead of blue and centred on the moon, and the moon is a stair-stepped block (our scene 800: draw 0 samples the offscreen target with Add blend; the offscreen scene seems drawn at the wrong scale or viewport). Next: compare each offscreen scene of that capture (replay with RECOMP_REPLAY_DRAWS=k) with ours (MURAMASA_PLAYER_SCENEINFO, _TEX).
- L5 2026-12-08: auto-captures of the MarvelousAQL logo with the reference runtime (`RECOMP_CAPTURE=<frame> RECOMP_CAPTURE_FRAMES=1 RECOMP_CAPTURE_EXIT=1`, no key needed) show frames of 2, 6 and 9 draws whose presented image is the whole logo: the colour buffers persist between scenes. The ordered history of PR #84 gives way to persistent per-buffer pictures (branch feat/stencil). The logo's orange swoosh also needs the stencil (mask draws `NEVER` + `REPLACE`, later draws `EQUAL`; the function number sits in bits 25 and up) and the coordinates of the 9-attribute layout (the attribute at stream offset 12). Still different: our logo scene has 28 draws per frame where the reference has 2-9, and the swoosh is incomplete.
