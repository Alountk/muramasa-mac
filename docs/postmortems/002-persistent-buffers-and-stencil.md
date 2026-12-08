# 002 Persistent buffers and stencil (PRs #85, #86)

## Symptom
Logo frames that hold two draws showed only those draws, not the whole image the reference shows; strokes were
missing.

## Cause
Two rules were absent. Colour buffers keep their contents from one scene to the next, and the scenes observed in the
logos begin with two full-screen draws whose stencil function is NEVER with a REPLACE operation (reference 1, then
0): they write the stencil and no colour. (Where such groups fall in a frame is not established: the title scenes
add a third, EQUAL draw, see page 005.) Treating them as ordinary draws or clearing the buffer each scene loses what was drawn before.

## Detection
Captures of consecutive frames in the reference runtime: at most nine draws a frame, yet the picture was complete.

## Fix and test
The player draws each ended scene onto the buffer's present picture and the rasteriser tests and updates a per-scene
stencil buffer. Tests in `crates/render/tests/scene.rs`, module `stencil` (for example
`the_stencil_starts_at_zero_in_every_scene`, `draws_that_never_set_the_stencil_are_not_tested`).

## Lesson
A wrong hypothesis cost time here: "the animation is stuck because the vertices are identical every frame". The
reference's own captures have identical vertices too; compare against the oracle before explaining a difference.
