# Postmortems

One page per defect that cost real investigation time: what the player showed, the root cause, how it was found, the
fix, the test that now pins it, and the lesson. Pages are written when the fix lands, never reconstructed later.
Template: Symptom, Cause, Detection, Fix and test, Lesson. Observations of the reference runtime are black-box only
(see `CLEANROOM.md`) and also get a row in `docs/SOURCES.md`.

| Page | Symptom |
| --- | --- |
| [001 Offscreen scenes](001-offscreen-scenes.md) | The MarvelousAQL logo showed only its text |
| [002 Persistent buffers and stencil](002-persistent-buffers-and-stencil.md) | The logos' brush strokes were incomplete |
| [003 Sampler-less fragment programs](003-sampler-less-fragment-programs.md) | The orange swoosh of the logo stayed incomplete |
| [004 Add-on content](004-addon-content.md) | The add-on selector never appeared |
| [005 Colour-fill program](005-colour-fill-program.md) | The title's koi was a grey rectangle and the moon washed out |
| [006 Review process](006-review-process.md) | Findings reached `main` that review had already raised |
| [007 Texture filtering](007-texture-filtering.md) | Menus looked jagged and frames jumped instead of sliding |
| [008 Render thread](008-render-thread.md) | Select Play Style and gameplay ran at about 45 ms a frame |
| [009 Window scaling](009-window-scaling.md) | The window showed the picture as blocks and the GPU ignored texture filtering |
| [010 A fill clears the buffer](010-fill-clears-buffer.md) | The unselected panel stayed lit and the previous panel showed through |
| [011 Vertex morph](011-vertex-morph.md) | Programs that blend vertex sets were drawn from their first set |
| [012 The fill covered a few pixels](012-fill-covers-target.md) | The offscreen clear cleared nothing, so panels piled up in one buffer |
| [013 Boot copy loops](013-boot-copy-loops.md) | The start-up ran at half speed because the interpreter ran the game's copy and fill loops one element at a time |
| [014 Load decompression](014-load-decompression.md) | Loading froze the picture for up to 900 ms because the interpreter ran the game's decompression routine |
| [015 Virtual clock too slow](015-virtual-clock-too-slow.md) | Loading hitched because the virtual clock ran the game at 44 % of the console's speed |
| [016 Loading too long in game time](016-clock-faster.md) | Loading and heavy frames stayed over 50 ms at a clock of 450; 700 gives most of the gain |
| [017 Saving closed the game](017-save-game-closed-the-game.md) | An unimplemented save import stopped the program when the game saved |
| [018 Half speed](018-half-speed-pad-read.md) | Every pad read waited for another vertical blank, so each step of the game took two |
| [019 Save menu at half speed](019-save-menu-texture-uploads.md) | Every texture was copied and uploaded again in every scene |
| [020 One core for three](020-one-core-for-three.md) | The picture froze during loading because the decompression thread held the only emulated core |
| [021 Radial blur copies](021-radial-blur-copies.md) | The opening's sword sweeps showed repeated blocks: the blur's copy passes keep their coordinates in register 4 |
| [022 Soft serif text](022-soft-serif-text.md) | Descriptions and statistics looked blurred: the font's cells are 32 texels, stretched over four times that |
| [023 Soft brush lettering](023-soft-brush-lettering.md) | Titles and kanji were blurred: pictures made for 960 x 544, now enlarged with a smooth sharp outline |
| [024 Slow load menu](024-slow-load-game-menu.md) | A new 4096 x 4096 texture for every read of an offscreen buffer; each buffer now keeps one |
| [025 No reverberation](025-no-reverberation.md) | Effects sounded dry: the reverb bus they send to gave nothing |
| [026 Broken accents](026-broken-accents-in-translation.md) | The Spanish translation puts letters in the cells of symbols; the enhanced text drew the symbols back |
| [027 Thin strokes lost](027-thin-strokes-lost.md) | Small words were hard to read: smoothing the outline and cutting it erased strokes one texel wide |
| [028 Xbox pad drawn as PlayStation](028-xbox-pad-drawn-as-playstation.md) | The drawing was chosen by name, and macOS names a Microsoft pad just "Controller" |
| [029 Xbox pad silent and slow](029-xbox-pad-silent-and-slow.md) | An Xbox pad gave `gilrs` no events on macOS, and the system held back its View button |
| [030 Trophy unlock stopped the game](030-trophy-unlock-stopped-the-game.md) | `sceNpTrophyUnlockTrophy` was not implemented, so the first trophy ended the run |
| [031 First-run folder handling](031-first-run-folder-handling.md) | Folders handed over by the environment, formats a valid path could break, errors that were not shown |
| [032 Enter never decrypted](032-enter-never-decrypted.md) | Enter on a console folder opened the chooser: the decrypt call sat behind a guard that is false for it |
| [033 Spanish saved without the translation](033-spanish-saved-without-translation.md) | The menu showed Spanish while the game ran in English because the translation was gone |
| [034 Moving the game could lose or hang](034-moving-the-game-could-lose-or-hang.md) | Pipes, fixed staging names, an original that changed during the copy, and a leftover only on stderr |
| [035 Button said Decrypting while moving](035-button-said-decrypting-while-moving.md) | The first-run button took its words from a yes/no flag written for decrypting alone |
| [036 The game fell behind without the JIT](036-game-fell-behind-without-the-jit.md) | Fluid runs had `MURAMASA_JIT=1` set by hand; the switch was off by default, so a plain launch ran the interpreter alone at 0.6 times real time |
| [037 Restart left a window open](037-restart-left-a-window-open.md) | The menu's restart replaced the player's process in place; under the launcher the old window stayed and a second game opened |
| [038 Output arrow stuck, screens not told apart](038-output-arrow-stuck-and-screens-not-told-apart.md) | Two sound outputs with one name made the right arrow loop on the first; screens were listed by name alone, which does not say which is which |
| [039 A replacement texture could break the scene](039-a-replacement-texture-could-break-the-scene.md) | The size in a replacement file's name was trusted: empty or huge ones broke rendering, and the read had no bound |
| [040 The menus' brush font was redrawn in Times](040-the-menus-brush-font-was-redrawn-in-times.md) | The brush font has the serif atlas's layout, so it was taken for the serif and drawn in Times New Roman |
| [043 The 0.1.3 zip and dmg were committed](043-release-builds-were-committed.md) | `dist/` was not ignored, so a release build entered the history |
| [044 0.1.5 could not be installed by the Update page](044-the-tools-broke-the-seal.md) | Helpers signed after the launcher broke the bundle seal |
