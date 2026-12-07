# GPU renderer for the player
Objective: draw the game's scenes on the GPU (Metal through wgpu) at 1080p, 2K and 4K without slowing the emulator; keep the CPU renderer as the test reference.
Branch: one PR per task from `main`. Delivery: ask-on-risk. Test runner: `cargo test --workspace`.

## Specs
- S1: "cuando llega al personaje de momohimo se ve relentizacion, el juego deberia ir a 30fps y lo suyo es a 60fps y en resoluciones diversas 1080p. 2k, 4k"
- S2: Measured (own, 2026-12-07): in the tutorial forest scene the game clock keeps 1.0 of wall time and the game presents 30 frames per second of game time, but only about 20 pictures a second reach the window (the lag gate drops about 11 a second), because drawing runs on the emulator thread.
- S3: The window shows pictures at 1080p, 2K or 4K (960x544 scene scaled by an integer or fitted factor); the output of the CPU renderer at scale 1 stays the reference the GPU output is compared with.
- S4: Assumption: 60 fps means showing the game's 30 fps smoothly at 60 Hz; true 60 fps game logic (interpolation or a frame-rate patch) is out of scope until asked.

## Tasks
- T1 (S3): split `render` into `prepare_scene` (vertices shaded, textures decoded, blends found) and the CPU rasteriser; output byte-identical. Route: inline. Commit: see PR (feat/prepared-scene), bench PNG `cmp` identical, 12+23 render tests
- T2 (S2, S3): `gpu` crate: draw a `PreparedScene` with wgpu at scale N into an RGBA image; test it against the CPU picture at scale 1 within a tolerance. Route: inline. Commit: see PR (feat/gpu-crate); credits scene at 4K in 10.4 ms (drawing + readback, preparing the scene not counted: 1.8 ms more), 1.8 ms at 960x544; the CPU figure of 29 ms a picture includes preparing, so the two are not end-to-end equals (GPU end to end is about 12 ms at 4K); mean difference from the CPU picture 0.003 (largest 66 on 166 of 2088960 channels, edges); 7 tests against the CPU picture, a mutation (subtract -> add) fails one
- T3 (S2, S3): player window on winit + wgpu presenting the GPU picture; keyboard mapping kept; resolution option. Route: inline. Commit: see PR (feat/player-gpu-window), done together with T4: winit window, wgpu surface, picture fitted with bars, `MURAMASA_PLAYER_SCALE`
- T4 (S2): the emulator thread only prepares scenes (about 3-5 ms) and leaves the newest in a mailbox; the window thread draws. Route: inline. Commit: same PR; 30 scenes per game second, game clock 1.0 of wall time for 90 s (was ~20 pictures a second with the CPU renderer in the emulator thread)
- T5 (S4): present at the display's rate (Fifo) with the game's 30 fps frames: the window redraws when a new scene arrives or on resize. Route: inline. Commit: same PR

## Log
- 2026-12-07 (own measurement): with the GPU window launched from a background shell, macOS App Nap stretched the pacer's short sleeps (9.7 s asked, 28.9 s taken) and the game crawled after ~30 s of wall time; the previous minifb window did not suffer it. `NSProcessInfo.beginActivity` (user-initiated, latency-critical) fixed it: 69.4 s of game time in 75 s of wall time.
- L1 (2026-12-07, user): "cuando llega al personaje de momohimo se ve relentizacion, el juego deberia ir a 30fps y lo suyo es a 60fps y en resoluciones diversas 1080p. 2k, 4k"
