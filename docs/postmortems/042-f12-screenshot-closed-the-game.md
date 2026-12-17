# 042: F12 closed the game

**Found by:** the first press of F12 in a running game; the window closed.

**What happened:** the player panicked in wgpu: `Usage flags RENDER_ATTACHMENT of Texture '<Surface Texture>' do not
contain required usage flags COPY_SRC`.

**Cause:** the window's surface was configured with `COPY_SRC` only when `MURAMASA_PLAYER_SHOT` was set at start. F12
asks for a screenshot later, so it read back a surface that could not be copied. The test of the file names never
touched the GPU, and the check of the key was left to a real window.

**Fix:** the surface is always drawn on and copied from (`surface_usage`).

**Test:** `the_window_picture_can_always_be_copied_for_a_screenshot` pins the usage flags. Pressing F12 in a real
window is still checked by hand.
