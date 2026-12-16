# 039: a replacement texture could break the scene

**Found by:** the review of pull request #179, before it was merged.

**What happened:** the loader took any replacement whose file matched the size in its name. A zero side made the CPU
renderer panic when it sampled the texture; a side beyond the GPU's limit made the upload fail on every frame, so the
scene was never shown; and the file was read whole before its size was checked.

**Cause:** the size in the file name was trusted. The game's own textures are bounded by the decoder
(`MAX_TEXELS`), and the replacement went around that bound.

**Fix:** a replacement with an empty side, a side over 8192 or more texels than the decoder allows is not taken, so the
game's texture is decoded; the file must be a regular file of the named size before it is opened, and no more than that
is read.

**Test:** `a_replacement_nothing_can_draw_is_not_taken`.
