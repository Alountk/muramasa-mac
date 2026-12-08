# 007 Texture filtering (this PR)

## Symptom
Menu panels and text looked jagged and moving frames seemed to jump from pixel to pixel instead of sliding; the
picture was less defined than the reference runtime's.

## Cause
The rasteriser, like the GPU sampler, took the nearest texel for every sample. The reference runtime samples the
game's textures with linear filtering: every one of its dumped draws that uses the game's block-compressed textures
(25,478 of 25,560 over the menu, title and fight captures) reports mag and min filter 1, and only the 82 draws that
sample a colour buffer (format `U8U8U8U8`) report 0, the nearest texel. With a sub-pixel move the nearest texel
changes in whole steps; a blend of the four around the point moves smoothly.

## Detection
The reference's per-draw dump lists each texture's filters. The descriptor words of our own runs fell into the same
two classes with the same 99 to 1 proportion (word 0 `0x80021400` for the game's textures, `0x00020000` for the
colour buffers), and the second class is the `U8U8U8U8` format with swapped channels.

## Fix and test
`Texture::linear`, set from descriptor word 0 (`texture::is_linear`: bits 10 and 12), and `Texture::sample`, which
blends the four texels around the point (centres at index plus a half, edges clamped) or takes the nearest one.
Colour buffers stay nearest. Tests: `filter_tests::*` in `crates/render/src/texture.rs` (nearest, linear, edges, the
two descriptor classes) and `filtering::a_linear_texture_blends_where_a_nearest_one_cuts` in
`crates/render/tests/scene.rs`.

## Lesson
The rule is correlated by class, not by draw: if a texture appears that is point-filtered with word 0 `0x80021400`,
the filter bits are not what was assumed and need measuring on that draw. The GPU path (window) still samples with
the nearest texel; it only shows the finished 960 x 544 picture and is the subject of the resolution work.
