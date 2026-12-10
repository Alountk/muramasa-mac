# 022: the serif text was soft

## Symptom

Descriptions, statistics and dialogue looked blurred in the window, although everything else was drawn at its size.

## Cause

The game draws this text one quad per character from a 1024 x 1024 atlas whose cells are 32 x 32 texels, made for a
960 x 544 screen. The colour buffers live on the GPU at the window's size (up to four times that and more), so each
cell is stretched over about 128 pixels. Higher internal resolution cannot add detail a texture does not have.

## How it was found

`MURAMASA_PLAYER_SCENEINFO` on a screen with a long description: 111 draws of 31 x 33 pixels each, all sampling one
texture; exporting it showed the whole font, Latin and Japanese.

## Fix

The texture decoder recognises the atlas by its layout and hands out one four times the size
(`crates/render/src/font.rs`). Latin characters are drawn again from the system's Times New Roman Bold, each fitted to
the box the original glyph filled, so the game's own spacing still holds. Other cells are enlarged from their texels.
The quads' coordinates are fractions, so nothing else changes. `MURAMASA_SHARP_TEXT=0` turns it off.

It costs one pause when the game first loads the font: about 55 ms to draw it, and a 64 MB texture to upload. In a
scripted run the longest pause between frames went from about 60 ms to between 130 and 155 ms.

## Not covered

The brush lettering of menus and titles, and the large kanji, are pictures with the words painted in, not text.

## Pinned by

`crates/render/tests/sharp_text.rs`, `crates/render/tests/sharp_text_decode.rs` and the player's
`text_is_redrawn_with_the_system_serif_unless_told_otherwise`.
