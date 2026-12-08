# 001 Offscreen scenes (PR #84)

## Symptom
The MarvelousAQL logo showed only the text; the swoosh and the clipped shapes were missing.

## Cause
The game draws parts of a picture into a colour buffer in one scene and samples that buffer as a texture in a later
one. The player decoded every texture from memory, where the buffer had not been written, so the sampling draw read
nothing. A second defect hid behind it: the surface byte order lives in bits 20 and 21 of the format word, and any
other bit names another base format, so only the four-byte `U8U8U8U8` surfaces may be read this way.

## Detection
Replaying the same frames in the reference runtime (black box) showed the logo complete and the draws that feed a
texture ahead of the draw that samples it.

## Fix and test
Scenes that feed a texture are drawn first and their pictures are handed to the sampling draw
(`render::BufferImage`, `offscreen_texture`). Tests: `offscreen::a_swizzled_descriptor_reads_the_buffer_in_z_order`
and the zero-size and tiny-target cases in `crates/render/tests/scene.rs`.

## Lesson
When a picture is incomplete, look for what the game draws into before looking at how it draws on screen.
