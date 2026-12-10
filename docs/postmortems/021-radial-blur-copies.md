# 021 The sword sweeps of the opening showed repeated blocks (this PR)

## Symptom
In the opening presentation, Momohime's fan-shaped sword sweep and the second character's sweep "replicated": the
radial blur showed vertical strips with jumps in brightness, a band below shifted from the one above, black edges,
and in some frames a grey band over the top 60 % of the screen. Reported by the user at 84 to 89 s of game time in a
recorded pad session. It predates the texture cache of #120 (checked with that change reverted).

## Cause
The blur is drawn by passes of vertex program `81429f38` that copy a strip of the screen into a work buffer
(`0xb2500000`) and back. Its vertices carry clip-space positions in register 0 and the texture coordinates in register
4, with nothing in register 8. The renderer read register 4 as a colour and register 8 as the coordinates, so:

1. every vertex sampled texel (0, 0), and the pass was taken for pixel space (no coordinates in register 8), so its
   quad went through the small rotation in its uniforms and came out three pixels wide. The work buffer kept the
   pictures of earlier passes, which the composite pass then laid over the screen;
2. in some frames the words at 16..18 of its uniforms, which other programs use as a coordinate scale, are zero. Read
   as "this draw does not sample", the copy drew plain white into the work buffer: the grey band.

## Detection
`MURAMASA_PLAYER_SCENEINFO` with `_RAW` on the scenes of the frames that showed the blocks: the copy pass had a box of
three pixels at the centre top and coordinates (0, 0), while its stream held -0.70..0.53 and 0.139..0.718 (the strip
142..735 of a 1024-texel buffer). The grey band came from the same pass with `-> None` (no texture) on frames whose
uniforms had zero at 16..18.

## Fix
A layout with two floats in register 4 and nothing in register 8 has its coordinates in register 4 (`uv_register`).
Such a draw always samples, whatever the words at 16..18 hold. The clip-space rule then sees its coordinates and places
it by its positions, as it already did for the menu's title strips.

## Test
`a_clip_space_copy_with_its_coordinates_in_register_4_lands_where_its_positions_say` and
`a_copy_with_its_coordinates_in_register_4_samples_whatever_its_scale_words_hold` (`crates/render/tests/scene.rs`)
copy the measured pass. The first failed by drawing nothing at the strip; the second by drawing it white. In the game,
the same pad session now shows both sweeps as blade trails, with no blocks and no grey band.

## Prevention
Register roles are per program: before reading an attribute by register, check that the layout matches the one that
was measured for that role.
