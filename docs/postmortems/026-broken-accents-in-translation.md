# 026: accented letters broken in the Spanish translation

## Symptom

With the Spanish translation, "fácilmente" showed a symbol in place of the "á". The game's own text was right: only
the enhanced text was broken.

## Cause

The translation puts "á", "é" and "í" in the atlas cells of "¬", "}" and "{". The enhanced text draws each cell with
the character its position stands for, so it drew the symbols back.

## How it was found

The same screen with enhanced text off showed the accent. The exported atlas showed the three letters in the cells of
the symbols, each the very picture of the accented letter elsewhere in the atlas.

## Fix

A symbol's cell whose face is identical to an accented letter's is drawn as that letter (`crates/render/src/font.rs`).

## Pinned by

`a_symbol_cell_holding_the_picture_of_an_accented_letter_is_redrawn_as_the_letter` in
`crates/render/tests/sharp_text.rs`.
