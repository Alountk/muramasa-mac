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

## Not yet known

- Where the code section starts inside each program, and the instruction size and encoding.
- Whether the game registers other programs at run time (for example from compressed archive entries).
- What the parameter tables look like (names, semantics, register assignments).

## Implication

The shader surface of this game is small: 64 tiny programs. Translating them to Metal by hand or with a small
translator is plausible if the instruction encoding can be worked out. That encoding is the open research item.
