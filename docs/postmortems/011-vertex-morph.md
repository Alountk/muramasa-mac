# 011 Vertex programs that blend vertex sets were drawn from their first set (this PR)

## Symptom
The panels of Select Play Style kept a static outline; the reference runtime's ragged border moves around the
selected panel.

## Cause
`docs/gxp-programs.md` (rounds sixteen and seventeen) documents vertex programs `81428b94` (two sets, rate in vertex
uniform word 22) and `814288e4` (four sets, weights in words 22 to 25). The renderer never implemented them: it read
the first position and colour set of every draw, so the animation that moves the game's weights or rate had no effect.

## Detection
Reading the programs the Select Play Style scenes use against the documented rounds; both appear in its offscreen
scenes with a layout of five and nine attributes.

## Fix
`read_morphed` blends the sets by the weights (the rate `r` of the two-set program is the weights `(1 - r, r)`);
other programs and layouts are untouched. Pinned by `the_two_set_vertex_program_blends_its_colours_by_the_rate`.

## Limits
The four-set path has no unit test and was only checked by eye; the weights come from two fitted draws in the
documented round. The unselected panel is still lighter than the reference's: that is a separate cause, not fixed here.
