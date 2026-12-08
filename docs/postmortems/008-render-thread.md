# 008 Render thread (this PR)

## Symptom
The Select Play Style screen and gameplay ran slower than the game's 30 frames per second (about 45 ms a frame at
234 to 395 draws a frame): backgrounds crawled and the selection frames did not move as in the reference.

## Cause
Emulation (about 15 ms a frame), scene preparation (about 10 ms) and CPU rasterisation (about 10.7 ms) all ran one
after the other on the emulator thread, so a heavy frame cost their sum. Titles and logos fit in 33 ms; these screens
did not.

## Detection
Split timers and a per-frame timeline (`MURAMASA_PLAYER_STATS`, `MURAMASA_PLAYER_TIMELINE`) over a scripted-pad run
to the selector: mean gap between handed frames 45 ms in that region.

## Fix and test
Preparation still runs on the emulator thread, since it reads the game's memory. It now knows only the shape of the
colour buffers (`render::prepare_scene_deferred`, `BufferShape`); a render thread owns the buffers, resolves the
textures read from them (`Deferred::resolve`) and rasterises. `prepare_scene_with` is the two steps in a row, so its
callers and tests are unchanged. Tests: `a_scene_prepared_knowing_only_the_shape_of_the_buffers_resolves_to_the_same_scene`
and `a_buffer_that_cannot_be_read_as_a_texture_is_decoded_from_memory_when_preparing`. Measured after: selector region
mean 33.4 ms, no gap over 50 ms; the 24 gaps over 50 ms in the first minute are loading.

## Lesson
A buffer that cannot be read as a texture must be decided while preparing (the memory is only valid then), which is
why viability is checked from the shape alone. The queue is bounded (6 scenes) so a render thread that falls behind
slows the emulator instead of growing without limit.
