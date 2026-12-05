# GXP shader programs in Muramasa Rebirth (PCSE00240)

All facts below are **measured by us** from the game's own patched executable (`patch0/eboot.bin.elf`) with
throwaway scripts; no third-party description of the GXP format was used. The public vitasdk headers leave
`SceGxmProgram` opaque, so the layout is being derived from the samples.

## What was measured

- 64 programs found by their `GXP\0` signature, all inside the executable. The two game archives
  (`NinPri.cpk`, `NinPriPatch.cpk`) show none by raw scan, but their entries may be compressed, so the absence is
  not proof.
- One version word for all 64: `0x02000501`.
- Header word at `+8` is the **total size in bytes** of the program: it matches the distance to the next program
  (within 3 padding bytes) in 62 of 62 contiguous pairs.
- Header word at `+0x2C` is `0x70` in all 64 (looks like a header length of 112 bytes).
- Words at `+0x0C` and `+0x10` are distinct in all 64 programs (look like identifiers/hashes).
- Sizes in bytes: min 212, median 297, max 687, total 19,856 for all 64 programs. Many are exactly 297, 220 or
  313 bytes (families of near-identical shaders).
- Flags word at `+0x14` takes 8 distinct values (`0x80001, 0x80805, 0x83041, 0x830c1, 0x83841, 0x838c1,
  0x90000, 0x90004`), probably vertex/fragment and feature bits.

## Second round (same method, own measurement)

- 21 of the 64 programs are exactly 297 bytes. Comparing them byte by byte, only these ranges differ: `+0x0C..+0x13`
  (the two identifier words) and seven single bytes in `+0xD6..+0xF2`. So those programs are the **same shader
  with a few changed bytes**, and the code lives around `+0xC8..+0xF4`.
- The 297-byte sample ends with the ASCII parameter name `_Tex` (a texture sampler), so it is a texture-sampling
  fragment program. The 212-byte sample has no such name.
- **Hypothesis (not verified):** instructions are 8 bytes (two 32-bit words) starting at `+0xCC`; the 297-byte program
  would then hold 5 instructions (`+0xCC..+0xF4`) and the 212-byte one a single instruction (`+0xCC..+0xD4`,
  `02 80 1d a0 3d 0c 80 40`). Evidence for: several second words share the pattern `?? 0c ?? 40`. Evidence
  against: header word `+0x28` is `0xCC` in the 297-byte program but `0xAC` in the 212-byte one, so it is not a
  fixed code offset, and I have not worked out what it is.

## Third round: the `gxp` crate reproduces the measurements

`crates/gxp` (Rust, tests with synthetic programs only; `cargo run -p gxp --example dump -- <executable>`) finds the
same 64 programs and 19,856 bytes. New fact from its size grouping: the 64 programs have only **20 distinct sizes**,
and inside a size group the members differ in very few bytes (4 to 15), except the two 305-byte programs, which
differ in 140 and are therefore two different shaders. So the game really has on the order of **20 shader
templates** plus small variations.

## Fourth round: how the 21 programs of 297 bytes vary

All 21 share the flags word `0x000838c1`. Against the first one, the differences fall into **four independent
groups**, which appear alone and in combination (11 distinct combinations seen):

| Group | Bytes | Change |
|---|---|---|
| A | `+0xD6, +0xD8, +0xE1` | `99,bc,47` -> `81,9c,f7` (always the three together) |
| B | `+0xEE` | `00` -> `05` |
| C | `+0xF0..+0xF2` | `21,0c,a0` -> `19,0a,90` or `d9,0a,90` |
| D | `+0xF1` | `0c` -> `0d` |

Independence of the groups suggests each one is a separate field inside one instruction (or a separate instruction)
that the game's variants toggle, such as a modulation or blend-related option. **Hypothesis, not verified:** no
instruction meaning has been established; confirming it needs a variant pair that differs in one group only
and a way to observe the rendered result.

## Fifth round: where the code is (verified on all 64)

Header words (little-endian, offsets from the program start), found by looking at which fields move with the
program size and checking the result on every program:

- `+0x3C`: **instruction count**. It grows by exactly 1 when a program is 8 bytes longer (212 -> 220, 289 -> 297 -> 305
  -> 313).
- `+0x40`: offset of the first instruction **relative to this field** (`0x84` in the samples, giving `0xC4`).
- `+0x68`: offset of the end of the code **relative to this field** (the parameter-name data follows it).
- Verified: `end - start == 8 * count` and `end <= size` for **64 of 64** programs. So an instruction is 8 bytes (two
  32-bit words) and every program's code starts at `+0xC4`. `Program::instructions()` implements this.

Resulting statistics (`cargo run -p gxp --example dump`): 427 instructions in total, only **82 distinct**.
All 64 programs start with the same instruction `(0x00000000, 0xfa440700)`. The 21 variants of the 297-byte shader
differ only in instructions 2 and 3 (group A) and the last one (groups B, C, D): the first, second and fifth are the
same in all of them. The final instruction of the 212-byte program, `(a01d8002, 40800c3d)`, resembles the fifth
instruction of the 297-byte ones, `(201dbc00, 40810c3e)`: same shape (`..1d.. / 40 8x 0c 3x`), different register-like
bytes. That is an observation, not an explanation.

Not yet known: what any bit field of an instruction means (opcode, registers, immediates).

## Sixth round: bit statistics of the 82 distinct instructions

Treating each instruction as a 64-bit value (second word in the high half):

- No bit is constant at 1; only bits 51 and 58 are constant at 0 (a weak sign of reserved bits).
- The **top byte** (bits 63..56) takes only 10 values: `fa f8 40 08 18 81 38 00 fb 10`, and it follows a strict
  pattern in the 64 programs (usage count in parentheses):
  - first instruction: always `fa` (64 of 64);
  - last instruction: `81` (48), `fb` (10), `40` (5), `10` (1);
  - second instruction: `f8` in 42 programs, otherwise the program goes straight to a `40`;
  - body: `40` (119), `18` (60), `08` (58), `38` (10), `00` (10).
- Whole programs reduce to **19 distinct top-byte sequences**, for example `fa f8 40 08 40 81` (21 programs),
  `fa 40 81` (9) and `fa f8 40 40 18 08 40 81` (6).

**Hypothesis (not verified):** the top byte (or its top five bits) selects the kind of instruction; `fa` is a
fixed prologue, `81`/`fb` closes the program (the `fb` group would be a different shader type, since its programs
carry other flag values), and `40`/`18`/`08` are the working instructions. To confirm it we need the same
operation seen in two programs with only the operands changed, which the 297-byte variants already provide for
the `40` and `81` classes.

## Seventh round: first behaviour checked against a reference

Method (runtime observation only; no decoder code was read): the running game was recorded for four frames
(Project Nativ's frame capture) and replayed through Nativ's software renderer and shader interpreter, stopping after
draw *k*, as an oracle for what each draw writes. The sceGxm call trace and the guest memory identified the
programs: the first word of the object passed to `sceGxmSetFragmentProgram` is the address of its GXP program.

Menu "Select Play Style" (frame 2200):

- **Draw 4** (the sunset background): vertex program `81428734`, fragment program `81426648` (297 bytes, 6
  instructions, parameter `_Tex`), texture 1024x512 BC3, bilinear. Vertices are 20 bytes: position in pixels
  (float2), colour (4 x u8, here white), texture coordinate in texels (float2); the vertex uniforms normalise by
  1/1024 and 1/512 and scale positions by 1/406 and -1/230.
  **Checked:** the output equals the bilinear sample of the texture at the interpolated coordinate. Over the quad
  (130,560 sampled pixels, x < 960) the median error against the oracle is 0.35/255 and 99%+ of pixels are within
  3/255 (`crates/bench/tests/menu_background.rs`, data-driven, skipped without the game's data).
  The vertex colour of this draw is (1,1,1,1), so it cannot tell "texture" from "texture x colour"; draw 5 does.
- **Draw 5** (a 20x20 glow sprite): fragment program `814263f0`, the same 6-instruction class (it differs from
  `81426648` only in a few operand bits of instructions 2, 3 and 5); texture 512x512, vertex colour
  (0.792157, 1, 1, 1); the target blends **additively** (`result = background + source`, clamped).
  **Checked:** `source = texture x vertex colour` fits the reference with mean error 1.34/255 and 88% of pixels
  within 2/255; the plain texture gives 2.55 and 72%. The red channel is the discriminator (a texel of 39 adds
  31 = 39 x 0.792, green and blue unchanged). The worst pixels (about 29/255) are at the sprite's edge, where the
  sprite is minified (28 texels onto 20 pixels) and plain bilinear is only an approximation of the sampler.
  Pinned by `draw_5_modulates_its_texture_by_the_vertex_colour`, which fails if the shader ignores the colour.
- **Draw 3** (a triangle that covers the screen): fragment program `81425728` (227 bytes, 2 instructions); the
  target is black afterwards and the fragment uniforms hold (0,0,0,1). Consistent with "output the uniform
  colour"; draws 1, 2, 155, 170 and 185 use it with zero uniforms and change nothing visible.
- Draws 1-3 only fill; the picture itself is drawn by draw 4.

Instruction words involved (hi_lo): `81426648`: `fa440700_00000000 f8000940_00000000 40c00dbc_af998206
08a44784_8f04003c 40810c3e_201dbc00 81a00d21_60000000`; `81425728`: `fa440700_00000000 40800d7e_f0198002`.
The 297-byte program used by another draw (`81427ef8`) differs from `81426648` only in three instructions' operand
bits.

## Eighth round: the 297-byte class is a two-axis grid

All 21 programs of 297 bytes (6 instructions, parameter `_Tex`, header flags `000838c1`) share instructions 0, 1
and 4. They differ along two independent axes (instruction words as hi_lo):

- **Axis A, instructions 2 and 3** (two variants):
  - A0 (15 programs): `40c00dbc_af998206`, `08a44784_8f04003c`.
  - A1 (6 programs): `40c00d9c_af818206`, `08a4f784_8f04003c`.
- **Axis B, instruction 5** (six variants; each is the base with a few bit fields changed):
  - V0 `81a00c21_60000000` (base), V1 `81a00d21_60000000` (bit 40 set), V2 `81a00c21_60050000` (bits 16 and 18),
  - V3 `81900a19_60000000`, V4 `81900ad9_60000000`, V5 `81900a19_60050000`.
  Counts: A1 has each of the six variants exactly once; A0 has V0, V1 and V2 four times each and V3, V4 and V5
  once each (15 programs). No other instruction differs between any two of the 21 programs.

**Axis A follows the texture format.** Over 5 recorded frames (about 1,100 draws): every draw of an A0 program
samples a texture of format `0x87000000` (BC3), and every draw of an A1 program a texture of format
`0x0c000000` (U8U8U8U8; names from the MIT vita-headers). No exception was seen. A1 appears in only 9 draws, so
the sample for that side is small. This is a correlation, not a decoded field.

**Axis B is unexplained.** Comparing the replay dump's fields over the same 1,103 draws, the value sets of
`blend`, `cull`, `depth`, stencil, stencil reference, `clip`, `fpoff`, `pm`, `pw` and the sampler `v` field are
identical for every variant that was drawn; what differs is geometry (primitive type and vertex count, viewport
offset 0 or 0.5) and, only for the A1 draws, the texture parameters (no mip levels, `u` field `0x2` instead of
`0x12`), which fits axis A following the texture. The 19 fragment-program objects found in guest memory carry
identical state words (`0x2000000`, `0x10018000`) whatever the variant. V3, V4 and V5 were not drawn in the
recorded frames. Checked behaviour so far: V0 (draw 5) is texture x vertex colour; V1 (draw 4) matches the plain
texture, but its colour was white, so V1 x colour is not verified. Next test: a V1 and a V2 draw with a
non-white vertex colour.

Method as in the seventh round (frame capture and replay of the running game as a black-box oracle).

## Ninth round: axis B follows the blend mode (V0 and V1 checked, V2 not)

Same method (frame capture and replay of the running game as the oracle), now over draws whose vertex colour is not
white. The fragment program output is the same for V0 and V1: `source = texture x vertex colour`, with
`source.a = texture.a x colour.a` (V1 with colour (0, 0, 0, 1) gives black, so the colour is really multiplied in).
What differs is how the target takes it:

| Variant | Draws checked | Target = | Mean error (of 255) | Other model |
|---|---|---|---|---|
| V0 (`814263f0`) | draws 5, 6, 7 of frame 2200 | `dst + source.rgb x source.a` (additive) | 0.37 (draw 6, alpha 0.5) | alpha blend: 28.98 |
| V1 (`81426648`) | draw 167 (colour black, 33,855 px) | `source.rgb x a + dst x (1 - a)` | 0.55 | additive: 42.38 |

Pinned by `v1_draw_alpha_blends_and_v0_draw_adds_weighted_by_alpha`, which fails if the shader ignores the colour.

- **Reading:** instruction 5 (the last one) varies with the blend the game pairs with the program: V0 additive,
  V1 ordinary alpha blending. The replay dump prints the same blend fields for both, so the blend is either
  baked into the program variant or held somewhere the dump does not print; the data cannot tell which.
  Either way a translator needs the variant to pick the target's blend, while the fragment shader body is shared.
- **V2** (`814269c4`): its only draws in the recorded frames (8, in frame 1000) have vertex alpha 0 and change
  nothing, so they do not discriminate; V3, V4 and V5 were never drawn. Untested.
- Draws 71, 205 and 209 use another vertex program (rotated quads, per-vertex colour sets) and were left out.

## Tenth round: which programs a fight binds (V0, V1, V2 and V5; not V3 or V4)

The menu frames only ever bound V0, V1 and V2 (the last with vertex alpha 0). A fight was played and observed two ways,
neither of which captures draws: the log of `sceGxm` calls from frame 4200 to 8100 (65 s of play, 2.4 million draw
calls) and one guest-memory dump at frame 6000, which gives each program object's word 0 (its GXP address).
Counts below are `sceGxmSetFragmentProgram` calls, so binds, not drawn pixels.

| Program | Binds | Size | Instr. | Instruction 5 |
|---|---|---|---|---|
| `81429174` | 104,245 | 297 | 6 | V1 |
| `81426648` | 62,718 | 297 | 6 | V1 |
| `814263f0` | 24,004 | 297 | 6 | V0 |
| `814269c4` | 11,754 | 297 | 6 | V2 |
| `81425a34` | 396 | 297 | 6 | V1 |
| `81426af0` | 3 | 297 | 6 | V5 |

- All six have axis A = A0 (`40c00dbc_af998206`), which matches the texture-format correlation (BC3).
- V2 is bound often in a fight (11,754 binds), but a bind says nothing about the vertex alpha of a draw: the only V2
  draws seen so far (round nine) had alpha 0, and whether a fight draws V2 with non-zero alpha is still unobserved.
  V5 is bound rarely (3 times) and V3 and V4 not at all in the fight. A bind is not a draw, so V5 counts as bound,
  not drawn; round nine's "never drawn" still stands for the frames it recorded, which these binds do not contradict.
- Eight more programs were bound (374, 366, 305, 313, 220 and 227 bytes, and a second 374-byte one); they belong to
  other classes and are untouched. The 374-byte program `814277a8` is the most bound of all (224,032).
- **Not verified at the time:** the blend and output of V2 and V5, which needed per-draw reference output. The frame
  capture that gives it ended the game when taken during a fight (the game called address 0 from `0x8125caf7`).
  Ruled out as the cause: the ~860 ms pause (menu captures pause as long and survive) and stale render targets
  being written back (the trace shows only the three present targets). The eleventh round has V2 and what fixed
  the capture.

## Eleventh round: V2 subtracts (per-draw output from a fight)

The capture tool was fixed (it compared all guest memory before every draw, which held the render thread far behind the
game during a fight; it now reads only pages written since the last draw, and a thread writes the file), so a fight can be
captured: 6 frames, 2,858 draws. That capture holds 15 draws of V2 (`814269c4`) and none of V5. Five of them (draws 512, 991, 1591, 2281 and 2768) have vertex colour (0.416, 0.420, 0.373, 0.784) over a texture that is
zero there and change nothing, so they do not discriminate. The other ten (515, 581, 994, 1060, 1682, 1748, 2321, 2387,
2771 and 2837) are two rotated sprites, a left and a right strip, with vertex colour (0.502, 0.753, 1, 0.502) over a
512x256 BC3 texture; each changes 920 or 924 pixels.

The shader output is again `texture x vertex colour` with `alpha = texture.a x colour.a`. The target takes it by
**subtraction**: `target = max(0, dst - source.rgb x source.a)`. On a white opaque texel the background (108, 81, 156)
becomes (44, 0, 28), which is minus (64, 96, 128) = (255, 255, 255) x colour x 0.502. Over the sprite's 2,090 pixels:

| Model | Mean error (of 255) |
|---|---|
| `dst - source.rgb x source.a` (subtract) | 1.11 |
| alpha blend (`source x a + dst x (1 - a)`) | 55.97 |
| `dst + source.rgb x source.a` (add) | 74.09 |

88% of those pixels land within 3 and 74% of the ones the draw changed; the rest is the edge of a rotated quad sampled
without the GPU's coverage rules. The same figures hold for the other draws I ran (581, 994, 1060, 2321 and 2837). Pinned by
`v2_draw_subtracts_its_source_weighted_by_alpha`, which fails (mean error 18.6) if the shader ignores the colour.

- **Reading:** axis B follows the blend, now with three values observed: V0 adds, V1 alpha-blends, V2 subtracts. The
  fragment output is shared. As in round nine, the data cannot say whether the blend is baked into the variant or held
  elsewhere.
- **The vertex program moves this sprite.** Its second uniform row, words 4 and 5, is a translation in clip space:
  (-0.221675, 0) reproduces where the sprite lands (the changed pixels sit at x offset -0.2214). The menu draws had
  zero there. Observed on this sprite only; the rest of the vertex program is not translated.
- **Still unobserved:** V3, V4 and V5 (V5 was bound 3 times in the fight of round ten but is not in this capture). V5 was
  drawn once in a later capture: see round nineteen; V3 and V4 are still unobserved.

## Twelfth round: the fog program and the sprite vertex program

`814277a8` (374 bytes, 9 instructions, parameters `_Tex` and `_Fog`) is the most drawn program of the fight capture: 1,566 of
its 2,858 draws (55%). Its last instruction is the V1 word (`81a00d21_60000000`), and it is drawn with vertex program
`81428734` in 1,479 of those draws (`814288e4` in 16 and `81428b94` in 71, not looked at). Same method as before (replay of
the running game as the oracle, fitted per draw).

**Fragment program.** `rgb = mix(texture.rgb x colour.rgb, fog.rgb, fog.a)` and `alpha = texture.a x colour.a`, taken by
ordinary alpha blending as in V1. The first four words of `_Fog` are (r, g, b, f) = (0.639216, 0.568627, 0.74902, f);
the colour is the same in every draw seen and f is one of 0.098, 0.196, 0.298 or 0.396, which follows the clip `w` below
(10.05 gives 0.098; 12.05 and 15.05 give 0.196; 22.05 and 25.05 give 0.298; 28.05 and 35.05 give 0.396).

**Vertex program `81428734`**, the one the menu sprites and the fight sprites share. `u[n]` is word n of the vertex
uniform dump `RECOMP_REPLAY_VERTS` prints (8 words per printed row):

| Output | From |
|---|---|
| clip x, y | `x * u[0] + u[12]`, `y * u[5] + u[13]` |
| clip w | `u[15]` (checked); clip z is `u[14]` by position only, not checked |
| texel coordinates | attribute 2 `x u[16], u[17]` (1/texture size) |
| colour | attribute 1 `x (u[18], u[19], u[20], u[21])`, a tint |

The pixel position is clip x, y divided by `w`. The menu draws have `w = 1` and a white tint; the fight sprites have `w`
from 10.05 to 40.05 and a tint of (0.705882, 0.615686, 0.909804, 1). The tint was found by fitting the fog: with a white
vertex colour the output was `(0.72, 0.61, 0.91)` times what `mix` predicts,, which is the tint on the third row of the vertex uniforms.

| Draw (of the fight capture) | f | Mean error without fog | Mean error with the model | Within 3/255 |
|---|---|---|---|---|
| 84 | 0.396 | 58.71 | 0.42 | 100% |
| 57 | 0.396 | 58.75 | 0.38 | 100% |
| 132 | 0.298 | 44.79 | 0.38 | 100% |
| 337 | 0.098 | 11.95 | 0.29 | 100% |
| 265 | 0.196 | 27.23 | 5.59 | 66% |

Draw 265 is a quad whose fourth corner is about 3 units off a parallelogram, so the affine texel mapping used to check
it is wrong along one edge; the other four are exact. The bench test uses draw 84, `w = 28.05`, with the fog colour and
factor and the tint written in the shader (`fog_program_mixes_the_tinted_texture_towards_the_fog_colour`; mean error 0.52
against 55.8 without fog). It fails with a fog factor of 0.2 (27.7) and with the tint dropped (6.1).

- **Limits.** Instructions 2 to 7 are not decoded: this is behaviour, not an instruction-by-instruction reading. `w`
  was constant over every sprite checked, so perspective-correct interpolation and the use of clip z are untested, and
  `814288e4` and `81428b94` are other programs. Whether f really follows `w` or the game just sets both per layer is not
  separable from these draws.

## Thirteenth round: `81427a98` is the fog program without the blend instruction

`81427a98` (366 bytes, 8 instructions, parameters `_Fog` and `_Tex`) is the second most drawn program of the fight
capture (205 of 2,858 draws, all with vertex program `81428734` except 6 with `81428b94`). Compared word by word with
`814277a8` (round twelve), instructions 0 to 6 are identical, instruction 7 differs in its first word (`40810c3d_201dbd00`
against `40810c3e_201dbd00`: `3d` against `3e`, which differ in two bits) and the V1 word (`81a00d21_60000000`) that
ends `814277a8` is missing. The `3d`/`3e` field may be an index or length that grows with the extra instruction; what it
encodes was not determined.

**Behaviour.** The same colour computation, `mix(texture x colour x tint, fog.rgb, fog.a)`, fits the replayed output:

| Draw | f | Colour | Mean error with fog | Without | Within 3/255 |
|---|---|---|---|---|---|
| 103 | 0.396 | uniform | 0.39 | 61.85 | 100% |
| 133 | 0.298 | uniform | 0.40 | not measured | 100% |
| 6, 10, 11 | 0.498 | vertical gradient (fan, black at the top corners) | 0.37 | 72.5 | 100% |

The gradient draws are the full-height backdrops (`w = 50.05`, fog alpha 0.498, the highest seen). The vertex colour is
interpolated barycentrically over the four triangles of the fan (`v0` is the centre).

- **Limits.** Every draw that fitted has an opaque texture (alpha 1 at every covered pixel), so whether the target is
  replaced or alpha-blended after this program is not observable here: replace and alpha-over give the same error. The
  scratch evaluator that produced the gradient numbers is not in the repository and there is no bench test for it (the
  bench shader has no per-vertex colour yet); the uniform-colour behaviour is the one pinned by round twelve's test.
  Draws 5, 47, 73, 93 and 147 changed no pixel inside the quad (hidden behind later work or fully off-screen) and
  say nothing.

## Fourteenth round: two programs with no texture at all

`8142710c` (305 bytes, 7 instructions, parameter `_Fog` only; 112 draws) and `81426e94` (313 bytes, 8 instructions,
`_Fog` only; 68 draws) are the same pair as in round thirteen: the second is the first plus the V1 word, and the
instruction before it differs by `3d` against `3e` again. Both are drawn with `81428734` and with a bound BC3 texture,
but neither program has a `_Tex` parameter.

**Behaviour.** `rgb = mix(vertex colour x tint, fog.rgb, fog.a)`, with the vertex colour interpolated over the fan as in
round thirteen. The texture is not used: its alpha runs from 0 to 1 over the covered pixels of draws 113, 114, 115 and
19 and does not matter, and in draw 550 (fog colour (1, 1, 1), f = 0.4, `w = 1`) a model that uses the texture colour
misses by 19.4 while the one that does not fits at 0.40.

| Program | Draws | Fog f | Mean error | Within 3/255 | Target after the program |
|---|---|---|---|---|---|
| `8142710c` | 8, 13, 18, 19, 20, 25, 113, 114, 115, 212 | 0.298 to 0.498 | 0.22 to 0.44 | 100% | not observable (vertex alpha 1 in all) |
| `81426e94` | 7, 12, 122, 550, 604 | 0.298 to 0.498 | 0.31 to 0.42 | 100% | alpha-over by the **vertex colour's** alpha |

For `81426e94` draws 7, 12 and 604 have a vertex alpha below 1: alpha-over with it gives 0.31 to 0.38, replacement
gives 16 to 19. Here the alpha is the vertex alpha with no texture factor.

- **Limits.** For `8142710c` the 112 draws seen all have vertex alpha 1, so replace and alpha-over are the same; the
  V1 word is absent, as for `81427a98`. Whether its output carries an alpha-blend instruction is not established,
  because the instruction words are not decoded. "The texture is unused" rests on the missing `_Tex` parameter and on draw 550, not on a decoding of the instructions. Draws 4, 9, 14 and 306 changed no
  pixel inside the quad and say nothing. Scratch evaluator only, no bench test.

## Fifteenth round: the colour-only program `81425fac`

`81425fac` (220 bytes, 3 instructions, no parameters; 24 draws in the fight capture) is `fa440700_00000000`, one
instruction (`40800c3e_a01d8002`) and the V1 word (`81a00d21_60000000`). `81425df4` (220 bytes, 13 draws) is identical
except that its last word is the V0 word (`81a00c21_60000000`).

**Behaviour of `81425fac`** (vertex program `81428734`, a bound texture that is not used):
`rgba = vertex colour x tint`, taken by alpha-over. The tint is vertex-uniform words 18 to 21 as in round twelve.

| Draw | Pixels | Mean error | Within 3/255 | Texture-based model |
|---|---|---|---|---|
| 497 | 150 | 0.44 | 100% | 44.5 |
| 971 | 134 | 0.43 | 100% | 51.3 |
| 514 | 478,474 | 0.39 | 100% | 35.1 |

Draw 514 is a full-screen quad with a vertical alpha gradient (vertex alpha 1 at the top corners, 0 at the bottom, 0.498
at the centre) and the tint (0.5176, 0.3373, 0.6471, 0.6275): alpha-over of the colour with its alpha, tint included,
fits at 0.39; leaving the tint's alpha out gives 16.0.

- **Limits.** Alpha-over versus add or subtract is separated here (add 32 to 65, subtract 63 to 72). `81425df4` is
  assumed to add by its last word, from round nine's blend table, but none of its draws was fitted: they are strips with
  coincident first vertices and a different vertex layout that the fan evaluator does not model (errors of 9 to 14 at
  best). `81425728` (227 bytes, parameter `_Color`, vertex program `8142580c`) was not looked at. Texture non-use rests on
  the program having no parameters and on the colour-only model fitting at 0.4 where the texture-based one misses by 35
  or more. Scratch evaluator, no bench test.

## Sixteenth round: vertex program `81428b94` morphs between two vertex sets

`81428b94` (544 bytes, 15 instructions) has two sets of attributes (`_aPosition1`, `_aColor1`, `_aUV1` and `_aPosition2`,
`_aColor2`) and a parameter `_Rate`, next to the `_wvp`, `_TexScale` and `_aMatColor` of `81428734`. It is drawn 71 times
with the fog program `814277a8`, 36 with `814263f0` and a few with others (170 of the capture's 2,858 draws in all).

**Behaviour.** `position = mix(position1, position2, rate)` and `colour = mix(colour1, colour2, rate)`; everything else
is round twelve's `81428734` (clip x, y, w, texel scale and the tint, with `rate` in the next uniform word after the
tint, vertex uniform word 22). In the replay dump the second set is attributes 3 (position) and 4 (colour).

| Draw | Fragment program | Rate | Mean error, lerp | Using only set 1 | Using only set 2 |
|---|---|---|---|---|---|
| 200 | `814263f0` | 0.4 | 0.37 (100% within 3) | 26.49 | 27.63 |
| 201 | `814263f0` | 0.4 | 0.33 | 8.83 | 10.94 |
| 202 | `814263f0` | 0.4 | 0.26 | 3.69 | 0.85 |
| 203 | `814263f0` | 0.4 | 0.36 | 20.08 | 16.91 |

Draw 200's two colour alphas differ (0.549 and 0.643), so the colour blend is exercised as well. The fragment model
used for the check, `texture x colour x tint` added to the target, also fits `814263f0` here (that program is therefore
a V0-class one; its own instructions were not read).

- **Limits.** Only rate 0.4 was tested with differing sets: in draws 357, 552, 558 and 566 the two sets are equal or the
  word read as the rate is not a rate (it was 100 in draw 558), so those cannot tell lerp from either set. Why that word
  holds 100 there is unknown, and whether the word is really `_Rate` rests on its fitting the lerp at 0.4, not on
  decoding the program. `814288e4` (four sets, 20 instructions, 16 draws) and `8142580c` are not looked at. Scratch
  evaluator, no bench test.

## Seventeenth round: vertex program `814288e4` blends four vertex sets by weights

`814288e4` (687 bytes, 20 instructions) has four position and colour sets (`_aPosition0` to `_aPosition3`,
`_aColor0` to `_aColor3`), one `_aUV1`, and the same `_wvp`, `_TexScale` and `_aMatColor` as the other sprite programs.
It is drawn 66 times in the fight capture (fragment programs `814263f0`, `8142710c`, `814277a8` and `81426e94`).

**Behaviour.** `position = sum(w_i x position_i)` and `colour = sum(w_i x colour_i)` over the four sets, with the weights
`w_0` to `w_3` in vertex uniform words 22 to 25 (right after the tint, where `81428b94` has its single rate). The
weights seen sum to 1: (0, 1, 0, 0) in most draws, (-0.009, 0.108, 0.953, -0.052) and (-0.035, 0.316, 0.793, -0.074).
Negative weights with a sum of 1 look like a cubic interpolation through four keys; that reading is an inference, only
the weighted sum was fitted.

In the replay dump the attributes are 0 (position 0), 1 (colour 0), 2 (position 1), 3 (colour 1), 4 (uv), 5 (position 2),
6 (colour 2), 7 (position 3) and 8 (colour 3). The fit uses texture x colour x tint added to the target, as for
`814263f0` in round sixteen.

| Draw | Weights | Mean error, weighted sum | Only set 1 | Only set 2 | Weights in reverse order |
|---|---|---|---|---|---|
| 2605 | (-0.035, 0.316, 0.793, -0.074) | 0.36 (100% within 3) | 27.74 | 23.72 | 24.95 |
| 2608 | (-0.035, 0.316, 0.793, -0.074) | 0.35 (100%) | 12.87 | 12.20 | 13.77 |

- **Limits.** Only these two draws had four different sets and weights other than (0, 1, 0, 0): the draws with weights
  (-0.009, 0.108, 0.953, -0.052) have four equal sets, so they fit with any assignment, and draws with (0, 1, 0, 0)
  (such as 206) covered no pixel in my check or were not scored. One set of weights is therefore tested on two draws.
  Texture and fog fits for the other fragment programs were not repeated here. Scratch evaluator, no bench test.

## Eighteenth round: the solid fill, `8142580c` with `81425728`

`8142580c` (250 bytes, 4 instructions, one attribute `aPosition`) and `81425728` (227 bytes, 2 instructions, parameter
`_Color`) are used together in 18 draws of the fight capture, six groups of three (draws 1 to 3, 598 to 600, 1077 to 1079,
1765 to 1767, 2404 to 2406 and 2854 to 2856). Each draw is four vertices at (-1, 1), (1, 1), (1, -1), (-1, -1) with indices 0 1 2 3
and primitive type `0x10000000`. That type is a triangle fan: the sprite draws of the earlier rounds (five vertices, indices
`0 1 2 3 4 1`) only fit as a fan around vertex 0. As a fan the triangles are (0, 1, 2) and (0, 2, 3), which cover the
whole clip square, so the position used as clip x, y covers the whole target; read as a strip the triangles would be
(0, 1, 2) and (1, 2, 3), which leave the left part of the square uncovered, and the black target excludes that reading.

**Behaviour.** In the last draw of every group `_Color` is (0, 0, 0, 1) and the whole 960 x 544 target is black after it
(0 non-black pixels of 522,240 in draws 3, 600 and 2856), whatever it was before: a full-target solid fill, with the
vertex position taken as clip coordinates (no `_wvp`, no scale). That the fill colour comes from `_Color` is an inference
(the parameter is (0, 0, 0, 1) in these draws and the result is black); a draw with a non-black `_Color` was not
observed, and the draws with `_Color` zero also affect the target (see the limits). In the first two draws of a group `_Color` is
(0, 0, 0, 0); the second changes no pixel (draws 2, 599, 1078, 1766, 2405 and 2855).

- **Limits.** The first draw of each group has `_Color` zero too, stencil reference 1 against 0 for the others (the draw
  state prints `st 0 200 0/0x1 ref 1` for the first two and `st 2 000 0x1/0x1 ref 0` for the fill), and my replay shows
  it changing 390,000 to 520,000 pixels. I did not establish why: the previous draw of the replay is the last one of the
  previous frame, so the change may be the frame boundary and not the draw. What the stencil does in these three draws is
  therefore not explained, and neither is where the groups sit in the frame. The instructions of either program were not
  decoded; the claims are the observed fill and the vertex coordinates. Scratch evaluator, no bench test.

## Nineteenth round: the first V5 draw, and three more programs

Seven captures were taken with F12 during play (frames 1339, 1418, 2141, 4397, 14062, 16969 and 20451; 8 to 3,659 draws
each; F12 writes `captures/frame_<n>.vfc` under the game's own `recomp` directory, not under the working directory, and
ignores `RECOMP_CAPTURE_FILE`). None has a V3 or V4 draw. Frame 20451 has one V5 draw.

**V5, `81426af0`** (297 bytes; last word `81900a19_60050000`), draw 1993 of frame 20451: a 128 x 128 BC3 texture
(`0x1e3c0040`) with texture alpha from 0 to 1, vertex colour (0.501961, 0.501961, 0.501961, 0.709804), `w = 1`, vertex
program `81428734`. The target loses exactly `texture.rgb x colour.rgb`:

| Model (scratch fit, 347 covered pixels) | Mean error (of 255) | Within 3/255 |
|---|---|---|
| subtract `rgb`, no alpha | 0.01 | 100% |
| subtract `rgb x colour.a` | 12.3 | 61% |
| subtract `rgb x texture.a` | 23.1 | 37% |
| subtract `rgb x texture.a x colour.a` (V2's rule) | 32.5 | 31% |
| alpha-over | 50.1 | 31% |
| add `rgb` | 123.4 | 31% |

So V5 subtracts like V2 but without the alpha weighting. The bench test
`v5_draw_subtracts_its_source_without_weighting_by_alpha` pins it: 0.013 for the unweighted subtraction against 31.4
(weighted), 74.5 (add, weighted by alpha) and 48.6 (alpha-over); with a colour of 0.25 in the shader it fails (21.6).
The two sets of numbers differ because the test goes through the bench renderer and its own blend helpers.

- **Limits.** One draw, 347 covered pixels (241 changed). Where the texture alpha is 0 the texture colour may also be
  0, in which case "no alpha weighting" and "premultiplied texture" cannot be told apart from this draw; I did not check
  the texture colour under alpha 0. V3 (`81900a19_60000000`) and V4 (`81900ad9_60000000`) remain unobserved, so what
  the `81900a19` word does without the `60050000` bit is still open.

**Two more programs.** `814268a0` (289 bytes, 5 instructions, parameter `_Tex`; 70 to 105 draws per capture) is
`81426af0` without its final word, the same pattern as `81427a98` against `814277a8` (round thirteen); instruction 4
is `40810c3d_201dbc00` against `40810c3e_201dbc00`. `81426164` (212 bytes, 2 instructions, no parameters, 8 to 21 draws)
is `81425fac` without its final word (`40800c3d_a01d8002` against `40800c3e_a01d8002`). Neither was fitted here; the
relation is read from the instruction words (both were fitted in round twenty-three).

**Program families.** Scanning the 64 dumped programs for a last word of the V3, V4 or V5 class finds exactly three
programs for each of the sizes 220, 297 (twice), 313 and 374 bytes: one per word (`81900a19_60000000`,
`81900ad9_60000000`, `81900a19_60050000`). The sizes and parameter names match the families of rounds twelve to
fifteen: 220 colour only (`81425fac` class), 297 texture only, 313 fog without texture (`81426e94` class) and 374 fog
with texture (`814277a8` class). The V3, V4 and V5 programs of the 220 family are `81425ed0`, `81426088` and
`81426314`. This is a reading of sizes, last words and parameter names, not a decoding.

## Twentieth round: vertex program `81429c78`, and what two more F12 captures add

Two more captures (frames 30833 and 35703; 1,629 and 1,715 draws) hold no V3 or V4 draw and no V5. They draw the same
fragment programs as before, with `814268a0` (100 and 98 draws) and `81426164` (68 and 69) now common, and one vertex
program not seen in the earlier captures: `81429c78`.

**`81429c78`** (434 bytes, 11 instructions) has attributes `_aPosition` (3 components), `_aColor`, `_aUV` and
`_aFogColor`, and parameters `_wvp` and `_TexScale`. It is drawn 65 to 69 times per capture, always with the V1 texture
program `81429174`, as four-vertex draws of two kinds:

- 64 x 32 BC3 texture quads at large positions (for example x 2,176 to 2,368, y 1,972 to 2,004), with vertex colour
  (1, 1, 1, 1), fog colour (0, 0, 0, 1), `w = 10.05`, scale 0.0198 and -0.035 and shift (-42.4476, 61.37);
- 10 x 17 quads over a 128 x 128 texture with vertex colour (0, 0, 0, 0): the ones checked (draws 735, 780, 798, 806
  and 1563) change no pixel.

**Behaviour.** For the first kind, the clip position is `(x x scale.x + shift.x) / w`, `(y x scale.y + shift.y) / w`
as for `81428734`, the texel coordinates are attribute 2 as given (the quad's u runs from -29.7 to 12.8 over a 64-wide
texture, so out-of-range coordinates occur), and the result is `texture x colour` alpha-blended (V1): mean error 0.19
(draw 492, 1,120 pixels) and 0.02 (draw 1279, 1,134 pixels), 100% within 3, with the texture addressed by clamping
(wrapping fails on draw 1279: 5.9). The fog colour attribute is (0, 0, 0, 1) in every draw looked at, so what the program
does with it is unobserved.

- **Limits.** Two draws fitted. The primitive type of these draws is `0xc000000` (31 draws) or `0x10000000` with four
  vertices (34 draws); the fit does not separate a triangle strip from a fan here, because the part of the quad that
  differs has texture alpha 0. The vertex order in the strips is a perimeter order, not the zig-zag a strip normally
  takes, which makes the fan reading more likely but is not shown. The 10 x 17 draws with zero colour were not explained.
  Scratch evaluator, no bench test.

## Twenty-first round: the Load Game band (`81428600`) and eleven more captures

Eleven captures (frames 1410 to 25094, 139 to 531 MB each; the Load Game screen and play) hold no draw with a V3 or V4
program (binds were not checked). Two programs not seen in a draw before appear.

**`81428600`** (305 bytes, vertex program) with fragment program `814283a8` (297 bytes, last word `81a00c21_60050000`, which is
V2 in the table above: the V2 member of the second 297-byte family, after `81428024` V3, `8142827c` V4 and before
`814284d4` V5). Fifteen draws, all in the Load Game capture; draw 526 is the first draw of a scene that composes onto
the main target. Positions arrive as clip coordinates and are used as given (x from -1 to 1, y from 0.474 to 0.827),
the texture coordinates are normalised (0 to 0.9375 by 0.0459 to 0.1396 of a 1024 x 1024 texture), the colour is white
and opaque, and the vertex uniforms still hold the usual scale (0.00246, -0.00434783), which this program does not
apply (the fit with positions as given is exact).
The texture is the previous scene's target (`0x22c00000`), sampled one texel per pixel over a 960 x 96 band at rows
47 to 143: the dark brush-stroke behind the save slot.

The target loses exactly `texture.rgb x colour.rgb`: mean error 0.00007 over the 960 x 96 band for the unweighted
subtraction, against 17.6 weighted by the texture alpha, 19.4 for adding and 44.9 for alpha blending
(`v2_draw_of_the_load_game_band_subtracts_without_weighting_by_texture_alpha`). The alpha stored in that texture is 0.035
in the middle of the band, so here it does not weigh the subtraction. This is not what draw 515 (program `814269c4`,
a BC3 texture) showed: there the texture alpha does weigh (weighting by texture alpha x colour alpha misses by 1.1,
colour alpha alone by 35, checked in a scratch test). Two readings fit both: `814283a8` ignores the texture alpha
where `814269c4` does not, or the alpha stored in this render target is not what the sampler returned. One draw cannot
tell which. The colour alpha is 1 here, so whether it weighs a V2 subtraction is not tested by this draw.

**`814274b8`** (374 bytes, `_Tex` and `_Fog`, last word `81a00c21_60000000`, the V0 word of the 374-byte family): six
draws in frame 6738 with `81428734` over a 512 x 512 texture, blend state 0. Fitted in round twenty-two.

## Twenty-second round: `814274b8` is the fog program with an additive target

`814274b8` (374 bytes) is byte-identical to `814277a8` (the fog program of round twelve, V1 word) except for the last
instruction word (`81a00c21` instead of `81a00d21`, the V0 word) and two words of the header (offsets 12 and 16, not
interpreted). It is drawn six times in frame 6738 (draws 3389 to 3394, vertex program `81428734`, 512 x 512 texture
`0x1e506300`, depth test on, blend state 0 as printed) as glow sprites: each is a fan of five vertices drawn as two
triangles (indices 0 1 2 3 4 1), not a parallelogram, sitting at the right edge of the 960-wide view (pixel x 871 to 1055,
so only the left part is visible), with `w` 10.05 and tints of (1, 0, 0, 0.5), (0.22, 0.21, 0.17, 1), (0.55, 0.52, 0.41, 1)
and so on. The texture is white with a soft alpha.

**Model.** `rgb = mix(texture.rgb x colour.rgb, fog.rgb, fog.a)`, `alpha = texture.a x colour.a`, and the target takes
`dst + rgb x alpha` (clamped), which is V0 as in round nine. What is new is the fog parameter: its first four words are
(0, 0, 0, 0.376471) here, so the fog colour is black and the "mix" darkens by `1 - 0.376471`. Every added pixel in
draws 3389 and 3390 is 0.62 of what an undarkened addition predicts, which is how it was found.

| Draw | Changed px | Mean error with the model | Without fog | Alpha blending instead |
|---|---|---|---|---|
| 3389 (visible part) | 1,939 | 0.20 | 7.65 | 9.74 |
| 3390 | 1,388 | 0.30 | 4.83 | 31.42 |
| 3391 | 417 | 0.66 (script fit, not in a test) | | |

(Errors are of 255. The first two rows are the bench test's, which skips pixels within 0.02 of a triangle edge; the
3391 figure comes from a scratch script that matched only changed pixels.) Draws 3392 and 3393 are thin slivers cut by
the screen edge (82 and 12 changed pixels) and fit worse (12.7 and 7.7 in the scratch script; not explained, edge
pixels are the first suspect and were not checked); draw 3394 changes no visible pixel.

- **Fog parameter words.** The dump shows the old fog colour (0.639, 0.568, 0.749) and 0.396 at words 7 to 10 of the
  fragment uniforms in draw 3389 but not in 3390, so those words are leftovers of the buffer. Using them as the fog colour
  fits worse (9.18 against 0.28 for draw 3389 in the scratch script). Draw 3388 (V1, `814277a8`) shows (1, 0, 0, 0.376471)
  in the same four words; what it draws was not looked at.
- **Pinned by** `v0_fog_program_adds_the_darkened_texture_weighted_by_alpha` (two draws; it fails with a fog factor of
  0.2: mean errors 3.6 and 2.3).
- **Limits.** Instructions 2 to 7 are still not decoded. Whether the fog factor follows anything (it is 0.376471 in all six
  draws, w constant) is untested.

## Twenty-third round: the two programs without a final word write what they compute

`814268a0` (`81426af0` without its final word) and `81426164` (`81425fac` without its final word) are both drawn a lot:
`814268a0` 180 to 257 times per capture (110 to 112 with `81428734` and 70 with `814288e4` in three of the captures,
all 257 with `81428734` in the fourth), `81426164` 34 to 129 times (10 to 101 with `81428734`). Only the draws with
`81428734` were looked at; the `814288e4` ones were not.

**`814268a0`** (draws 4, 5, 66, 67 and 353 of the capture of frame 23468): output is `texture.rgb x colour.rgb` written
to the target. Draw 353 has a vertex colour that fades from (0.471, 0.588, 0.714) to black and fits to 1.5 of 255 (texture
alone: 10.5); draws 66 and 67 (white vertices) fit to 0.38 and 0.41. Draws 4 and 5 are sprites magnified about 14 times:
97% of their pixels are within 3/255 and the other 2.7% are exactly the pixels the draw left at the previous colour (not
written; the stencil and depth state was not examined). Every texture used with this program and `81428734` in the
three captures (15 of them) is opaque, so a fractional texture alpha is untested, and so is the difference between a
replacing write and alpha-over; the sprites with a fractional-alpha texture seen in this capture use `814288e4`.

**`81426164`** (draw 350 of the capture of frame 16553 and 25 others): a band of opaque black vertices, written as
black (0.00 of 255); adding or subtracting black would leave the target unchanged and misses by 11.8. Every draw of
this program looked at (about 25, four captures) has black vertices with alpha 1, so neither colour nor alpha is tested
beyond black.

**Reading.** Both fit the same output as the programs they relate to (`81426af0` texture x colour, `81425fac` colour
alone), with the target taking the result as a plain write (or alpha-over of an opaque source) instead of V5's
subtraction or V1's blend. That matches the missing last word being the instruction that sets how the target takes the
result, but it is a reading of the words and the fits, not a decoded instruction.

- **Pinned by** `texture_program_without_a_final_word_writes_texture_times_vertex_colour` and
  `colour_program_without_a_final_word_writes_the_vertex_colour` (both fail when the colour is dropped or the result is
  added: mean errors 10.5 and 11.8). The test helper for non-rectangular draws now interpolates vertex colour.
- **Limits.** Alpha is untested for both programs. The 70 and 28 to 30 draws with `814288e4` were not looked at.

## Not yet known

- Where the code section starts inside each program, and the instruction size and encoding.
- Whether the game registers other programs at run time (for example from compressed archive entries).
- What the parameter tables look like (names, semantics, register assignments).

## Implication

The shader surface of this game is small: 64 tiny programs. Translating them to Metal by hand or with a small
translator is plausible if the instruction encoding can be worked out. That encoding is the open research item.

## Parameter table (verified on all 64 programs)

Measured with the same method (own scripts over the game's executable; no third-party description used).

- Header word `+0x24` is the **number of parameters**. It equals the number of names found after the code in all 64
  programs (0 to 4 per program).
- The table starts where the code ends (`+0x68` plus word `+0x68`). If header word `+0x18` has bit `0x10000000`
  set, **8 bytes of prefix** come first (it is set in the 24 programs that declare a uniform; the prefix word 0 is
  `0x0e` in all of them, the meaning of both prefix words is not worked out).
- Each entry is **16 bytes** (four little-endian words): word 0 is the offset of the NUL-terminated name **relative
  to the entry itself**; the names follow the table in order. With this rule the names of all 64 programs are read
  back exactly (100 entries).
- The low nibble of word 1 is the kind: `0` attribute (36 entries), `1` uniform (31), `2` sampler (33), matching the
  parameter names (`_aPosition`, `_wvp`, `_Tex`) and the public `SceGxmParameterCategory` numbering.
- Word 3 takes the values `0, 4, 8, ... 32` for attributes (a register offset, as the attribute's `regIndex` would
  be), `0, 16, 18, 22` for uniforms and always `0` for samplers. **Hypothesis, not verified:** it is the resource
  index the SDK returns (attribute register, uniform offset, texture unit). It needs the game's own attribute
  `regIndex` values compared with it to be confirmed.
- Not worked out: the other bits of words 1 and 2 (types, component counts, array sizes) and the prefix.

`gxp::parameters` reads the table; the kernel answers `sceGxmProgramGetParameterCount`, `sceGxmProgramGetParameter`
and `sceGxmProgramParameterGetResourceIndex` from it (a parameter handle is the guest address of its entry).

