# render-targets: draw the scenes that feed textures

Objective: menus, title and logos compose their picture from offscreen scenes; draw those first. Branch: feat/render-targets (not started). Delivery: ask-on-risk. Test runner: `cargo test --workspace`.

## Specs
- S1 (user, 2026-12-08, verbatim): "la siguiente iteracion es que se viera toda la presentacion bien y los menus correctamente, son partes que se van a utilizar constantemente"
- S2 (user, verbatim): "comparado con el de nativ aqui va directamente a muramasa, no pasa por el selector de muramasa o los dlcs"
- S3 (measured, reference replay of captures frame_227/1435/1665/1920/2065 under dump/decrypted/PCSE00240/recomp/captures): a presented scene can sample a colour target another scene rendered (texture address 0x22c00000 = target of scene 9, 960x544, stride 1024; the menu strips use rows 47..143 of it). We draw only the presented scene, so those textures read empty memory.
- S4 (assumption): the first three draws of each scene (vertex program 0x8142580c, fragment program 0x81425728, four +-1 vertices, no blend) are clears of the target, not stencil passes; check their fragment uniforms before relying on it.
- S5 (measured): the selector screen ("Play Muramasa Rebirth" / "Genroku Legends", frame 227) appears in the reference before the Aksys logo; ours goes straight to it. Nothing in `crates/` answers the add-on content calls (`sceAppUtil` add-on mount/info); `dump/own/addcont/PCSE00240/` holds four packs.

## Tasks
- T1 (S3): kernel records, per ended scene, its colour surface (data, width, height, stride, format; layout written by `sceGxmColorSurfaceInit`: words 3..6) with its draws, latest per data address. Route: inline.
- T2 (S3): render prepares the scenes that feed a texture first and uses their picture as the texture (recursion with a depth limit, never the scene itself). Route: inline.
- T3 (S4): clears of the target (check against the reference with RECOMP_REPLAY_VERTS).
- T4 (S5): add-on content calls and the selector.
- T5: compare each reference capture with our scene (title "Please press X", title menu Begin/Back, Vanillaware emblem, Select Play Style, character page).

## Log
- L1 2026-12-08 (user): "la siguiente iteracion es que se viera toda la presentacion bien y los menus correctamente, son partes que se van a utilizar constantemente, si necesitas que hagamos pruebas con nativ para ver que falla solo dimelo"
- L2 2026-12-08 (user): "de momento con esto creo que tenemos para trabajar" (after the F12 captures listed in S3, plus 665, 2309, 2747, 2941, 3225, 3445 not yet looked at).
- L3: PR #82 merged: clip-space title strips (vertex program 0x81428600). Reference tooling: gfxreplay built from the recipe in Engram topic muramasa-rust/replay-oracle.
