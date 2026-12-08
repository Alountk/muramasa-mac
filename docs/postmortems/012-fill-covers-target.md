# 012 The solid fill covered a few pixels (this PR)

## Symptom
In Select Play Style the unselected panel was lit (pink or lavender) where the reference runtime shows it almost
black, and two panels showed in a buffer that should have held one.

## Cause
The solid fill's vertex program (`8142580c`, `docs/gxp-programs.md` round eighteen) has no matrix: its corners of
-1..1 are clip coordinates. The renderer sent them through whatever uniforms the draw carried, so the fill covered a
box of two or three pixels. With the fill now replacing the target (postmortem 010) the clear that opens every
offscreen scene still cleared nothing, and the previous scene's panel stayed in the buffer.

## Detection
Exporting the colour buffer a composite draw samples (`MURAMASA_PLAYER_SCENEINFO_TEX`) showed both panels in a buffer
the reference runtime holds one in; the scene dump showed the fill's box as `[480, 272]-[481.9, 274.4]`.

## Fix
`takes_clip_space` is true for the fill's vertex program. Pinned by
`the_solid_fill_vertex_program_covers_the_whole_target_whatever_its_uniforms`.

## Known side effects
The clear now also happens in other offscreen scenes. On the sampled frames the Basiscape logo lost a green fringe and
the Vanillaware logo's glyph is dark teal where the reference's replay shows it black after later draws of its scene;
that difference is not explained yet.
