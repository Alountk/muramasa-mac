# 023: the brush lettering was soft

## Symptom

Titles, menu entries and the large kanji looked blurred, with stair-stepped edges, next to the redrawn serif text.

## Cause

They are pictures made for 960 x 544, stretched to the window's size. Filtering blurs the edge; hardening it alone
shows the steps of the original.

## How it was found

Exporting the textures of the play style screen: one 1024 x 1024 atlas held all its kanji and words as white shapes.

## Fix

Such an atlas is enlarged four times, its outline smoothed by well under one original texel and cut sharp
(`crates/render/src/lettering.rs`). Where the original fades softly the plain enlargement stays. The look was chosen
by the user among mock-ups. The smoothing and the cut were later removed: see [027](027-thin-strokes-lost.md).

`MURAMASA_SHARP_TEXT=0` turns it off together with the serif text.

## Not covered

Atlases that mix lettering with coloured art, such as the item names, are left as they are.

## Pinned by

`crates/render/tests/sharp_lettering.rs` and `crates/render/tests/sharp_text_decode.rs`.
