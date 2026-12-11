# 027: thin strokes of the small lettering were erased

## Symptom

With the enhanced text, small brush words were hard to read: "Tiempo Total" showed as "Tiempc Tctal", "Obtenidas" as
"Cbtenidas". The large kanji looked right.

## Cause

The enlarged outline was smoothed (about half an original texel) and then cut at half opacity. A stroke one texel wide
and not quite solid ends up under that level after the smoothing, so the whole stroke disappeared.

## How it was found

Reported by the user. The same words with the enhanced text switched off had all their strokes, and changing the
serif font changed nothing: the words are pictures, redrawn by `lettering.rs`.

## Fix

No smoothing and no cut: the plain four-times enlargement with its edge made steeper
(`crates/render/src/lettering.rs`). The user chose it among mock-ups taken in the game.

## Lesson

The look of [023](023-soft-brush-lettering.md) was judged on large kanji and titles. An image filter has to be judged
on the smallest thing it is applied to as well.

## Pinned by

`a_thin_faint_stroke_is_not_lost` in `crates/render/tests/sharp_lettering.rs`.
