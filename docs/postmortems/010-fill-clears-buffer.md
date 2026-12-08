# 010 A fill clears the buffer (this PR)

## Symptom
In Select Play Style the unselected panel was lit (lavender or pink) where the reference runtime shows it almost
black, and the panel of the previous selection stayed visible behind the next one.

## Cause
The game opens every offscreen scene with a draw of a fill program (one `_Color` uniform) that writes transparent
black. Its fragment program has no blend state, so the reference runtime replaces the buffer with it. The renderer
alpha-blended every fill, and an alpha blend of alpha 0 changes nothing: the buffer kept the panel the last scene
had drawn, and the next scene was drawn over it.

## Detection
Side-by-side of the same state in both runtimes, then the reference runtime's draw list: each of the three
offscreen scenes of a frame begins with the 4-vertex fill, and the composition draws read the buffer after each.

## Fix
`Blend::Replace`: a draw of a fill program writes its colour and alpha as they are (CPU rasteriser and GPU
pipeline). Pinned by `a_transparent_fill_clears_what_was_drawn_before_it`.

## Prevention
A blend inferred from the program's last instruction word is an assumption; programs with no recognised word and
no blend state should be checked against the reference draw by draw before trusting alpha blending.
