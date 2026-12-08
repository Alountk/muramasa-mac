# 003 Sampler-less fragment programs (PR #87; follow-ups in #86)

## Symptom
The orange swoosh of the MarvelousAQL logo was drawn as ghosted texture instead of flat bands.

## Cause
The brush strokes use a fragment program whose parameter table declares no sampler, so the texture left bound is
ignored and the stroke is the vertex colour. The player sampled the bound texture anyway. Along the way a wrong
rule was tried and rejected: comparing a vertex stream's offset with another to detect a position copy would have
broken the game's real layout (stream 1 offset 0 is a position copy); the copy is now detected by comparing values
over all vertices.

## Detection
Rendering single draws of the reference's replay (`RECOMP_REPLAY_DRAWS`) and reading the programs' parameter tables.

## Fix and test
`render::program_samples` reads the table; unreadable programs still sample. Tests:
`a_fragment_program_without_a_sampler_ignores_the_bound_texture`, `..._with_a_sampler_reads_the_bound_texture`,
`a_fragment_program_that_cannot_be_read_still_samples`, `coordinates_beginning_at_the_origin_are_not_taken_for_a_position_copy`.

## Lesson
The parameter table is evidence: read what a program declares before guessing what it does.
