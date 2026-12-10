# Roadmap

Status: **proposal**, written 2026-12-04. Nothing here has been agreed as a commitment; it is the maintainer's and the
assistant's current reading of what separates the repository from a game that boots. Items marked *(assumption)* are
not verified yet and each phase says how it would be verified.

The goal is stated in `README.md`: run *Muramasa Rebirth* (PS Vita, PCSE00240) natively on Apple Silicon with an
independent runtime that implements the system API the game imports, under `MIT OR Apache-2.0`. Read `CLEANROOM.md`
before any phase: every design decision records its source in `docs/SOURCES.md`, and nothing of the game, its
firmware or anyone's GPL code enters the repository.

## Where we are

| Area | State |
|---|---|
| GXP shader behaviour | Round 23 of `docs/gxp-programs.md`. The game has 64 small fragment/vertex programs. The common vertex programs and fragment variants V0, V1, V2 and V5 are fitted against per-draw reference output, each pinned by a test in `crates/bench/tests/`. V3 and V4 have never appeared in a draw. Instruction encoding is **not** decoded. |
| `sceGxm` surface | Inventoried (67 functions, `docs/game-gxm-imports.md`). Object model, shader patcher, textures and draw state are implemented (`gxm.rs`, `patcher.rs`, `texture.rs`, `draw.rs`): every draw is recorded as a `DrawCall` snapshot (state, programs, streams, textures, uniform bytes); nothing is rasterised yet. On the decrypted content the game now runs 63 scenes with 1226 draws in 6 s of virtual time without an unhandled import (`MURAMASA_DRAWS=1` lists the draws of the last scene: triangle strips of 4-6 vertices, 3 vertex programs, about 5 fragment programs). Audio: `sceAudioOut` blocks reach the Mac's audio output in the player, but `sceNgs` still mixes nothing, so they are silence (see Phase 6); the controller reads a neutral pad. A software renderer (`crates/render`, `MURAMASA_PNG=file.png` on the `run` example) already draws the last scene from those snapshots: BC1/BC2/BC3 textures, triangle fans, strips and lists, the viewport and a matrix from the vertex uniforms; the AKSYS GAMES logo comes out recognisable. Fragment programs are not decoded (a modulate stand-in is used) but the blend follows the program's last instruction word (alpha, add or subtract); depth state is not modelled; `MURAMASA_PNG_EVERY=N` writes a picture every N scenes, and nothing is compared with the reference frames yet (the game's title and menu are not reached without input). |
| Other system libraries | All 299 imported symbols (295 functions, 4 variables, 33 libraries) are named in `docs/imports.md`, from the `sce` crate's reading of the import table and the public vitasdk NID database. Biggest: SceGxm 67, SceLibc 33 (+3 variables), SceNgs 32, SceLibKernel 24, SceCommonDialog 19, SceNetCtl 12, SceLibm 11. |
| CPU, loader, kernel layer | Loader started (`crates/loader`): guest memory, segment mapping, relocation of the five modules and the list of import stubs. CPU interpreter started (`crates/cpu`: Thumb-state registers and flags, the 16-bit instructions that matter for running code, and from the 32-bit forms the branches (`b.w`, `bl`, `blx`, conditional `b.w`), data processing with a modified immediate or a shifted register, and the plain-immediate forms `movw`, `movt`, `addw`, `subw`, `bfi`, `bfc`, `ubfx`, `sbfx`; and the single loads and stores (`ldr`/`str`, halfword, byte, signed; 12-bit, 8-bit with indexing and write-back, literal and register offsets); `ldm`/`stm`/`push.w`/`pop.w`, `ldrd`/`strd` and `tbb`/`tbh`; the `run` example executes the game's real entry point, logs its calls into imports (answered with 0 for now) and stops at the first unmodelled instruction: the game's own five modules are loaded and their start routines run (the `SceLibc` imports are bound to the game's own `libc.suprx`), then the executable's start routine runs as a thread and the engine creates its own (the CRI middleware threads, the render thread), sleeps, waits on event flags and mutexes, and reads its content through `app0:` (read-only files over the user's own `patch` + `app` directories: open, read, pread, lseek, getstat); with `MURAMASA_LENIENT=1` the survey now reaches GXM set-up, the next stop; VFP register transfers (`vmov` with a core register, `vmrs`/`vmsr`, `vldr`/`vstr`, `vldm`/`vstm`/`vpush`/`vpop`) and arithmetic (add, sub, mul, div, multiply-accumulate, abs, neg, sqrt, compare, `vcvt`, `vmov` immediate; round-to-nearest only, no fused multiply-add) are in; IT blocks, 16-bit extend/reverse, shifts by register, extends, `rev`, `clz`, multiplies and divides are in; NEON covers the integer and single-precision arithmetic, bitwise, compare, shift, permute and immediate forms and the `vld1`/`vst1` lane forms the game uses; exclusives, barriers and preload hints are in; no `svc`, ARM state, `vld2`..`vld4` or the fused VFP operations yet). Kernel layer started (`crates/kernel`: a deterministic cooperative thread scheduler with virtual time, mutexes, lightweight mutexes and conditions, event flags, sleeping and vertical-blank waits, memory blocks, per-thread TLS areas, the process parameter block, linking of module exports to imports; an unknown import is an error, never a silent success; files, GXM and the rest are next, see the survey in the `run` example with `MURAMASA_LENIENT=1`). The CPU strategy is decided (interpreter first, `docs/decisions/0001-cpu-execution.md`). |
| The game running | No. The running game is used only as a black-box oracle (Project Nativ, GPL-2.0, never read or copied). |

Crates: `gxp` (program reader, 129 lines) and `bench` (headless wgpu shader bench, 244 lines). The repository holds
measurements and a test bench; it holds no runtime yet.

## Principles

1. **Measure, then write.** A behaviour enters the code only with a reference observation and a test that fails when
   the behaviour is wrong (a mutation check, as in the bench tests).
2. **Say what was not tested.** Docs list limits next to every finding (for example: alpha untested for `814268a0`).
3. **Smallest vertical slice first.** Each phase ends with something that runs and can be checked, not with a pile of
   unconnected functions.
4. **The oracle is for checking, not copying.** Reference captures may guide and verify; they never supply code or
   structure. Anything from a forbidden source is rewritten from allowed ones and noted in `docs/SOURCES.md`.
5. **Nothing of the game ships.** Tests that need game data skip when it is absent (`game/` is ignored by git).

## Phases

Each phase has an exit criterion. They overlap in practice; the order is the dependency order.

### Phase 0: close the shader catalogue (current, time-boxed)

The shader work has reached diminishing returns: each round explains one more program but does not bring the game
closer to running. Finish what is cheap and stop.

- Fit or classify the remaining programs: `814288e4` draws of `814268a0` and `81426164`, the unfitted programs
  listed under "Not yet known" in `docs/gxp-programs.md`, and the 10 x 17 zero-colour `81429c78` quads.
- Look for V3 and V4 in new captures (pad button R1 in the patched Nativ build, played at moments not yet captured).
  If they never appear, record them as unobserved and do not block on them.
- Settle the open alpha questions (whether the V2 subtraction weighs the texture alpha, and whether alpha-over or a
  plain write applies for the two "no final word" programs) only if a capture hands them over for free.

**Exit:** every program the game draws in the captures taken is either fitted with a test or listed as unobserved
with the reason. No further rounds unless a later phase needs one.

### Phase 1: inventory the system surface

Produce, for the 295 imports, what the game needs from each, so that later phases can be sized and ordered. The
table itself is already read (the `sce` crate); what is left is naming and measuring.

- Naming the functions is done: `docs/imports.md` names all 299 symbols (names from vitasdk/vita-headers, MIT; the
  licence is in the file and in `docs/SOURCES.md`).
- Mark each function as *used at boot*, *used in menus*, *used in play* or *never reached*, using traces of the
  running game as the oracle. Keep the traces local.
- Record the argument conventions and the structures each function takes (from headers and from observation).

**Exit:** `docs/imports.md` with one table per library and a usage column (the names are there; the usage column is
not); a short list of the functions that decide
the plan (threads, memory, file access, display, audio).

### Phase 2: decide how to execute the game's CPU code

**Decision record:** `docs/decisions/0001-cpu-execution.md` (accepted 2026-12-05: interpreter first as the reference, JIT if
measurement asks for it, ahead-of-time translation deferred).

The game's executable is a 32-bit little-endian ELF for ARM (machine 40, EABI version 5; measured 2026-12-04 from
`eboot.bin.elf` with a throwaway header reader). A survey of its code segment (about 4.1 MB) reads mostly as Thumb-2
(about 32% of halfwords look like 32-bit Thumb prefixes, 12,000 `push {..,lr}` and 22,400 `pop {..,pc}` halfword
patterns) with a minority of ARM-state code (about 1,000 `stmdb sp!` words, some of which may be data). That is a
heuristic count, not a disassembly; the exact architecture revision is not stated by the header (it has no section
headers). Apple Silicon cores do not execute 32-bit ARM *(assumption, from Apple's documentation: confirm on the
target machine)*, so something has to run it. This is the largest open decision and it shapes everything after it.
**What the instruction survey says** (measured 2026-12-05 by walking every function the unwind index lists; Thumb 16-
and 32-bit instructions are told apart by their first halfword, and literal pools inside a function are walked as if
they were code, so counts are approximate):

- **All the code of the main executable is Thumb-2** (`eboot.bin.elf`; the five other modules are in the next list). The 292 ARM-state functions are exactly the import stubs (see Phase 3):
  295 stubs of 16 bytes, 4,720 bytes in total. The other 16,592 functions are Thumb, 1,025,181 instructions of which 47%
  are 32-bit. A CPU for this game needs Thumb-2 plus the VFP and NEON below; ARM state is needed only if the stubs are
  executed, and the plan replaces them anyway.
- **The 479,195 32-bit Thumb-2 instructions of the executable, by group** (measured 2026-12-05 with the same walk; the
  group is read from the first halfword's opcode fields of the manual's 32-bit decode table): data processing with a
  modified immediate 18.4%, VFP/NEON/coprocessor 18.2%, plain binary immediate (`movw`, `movt`, `addw`, `subw`,
  bitfields) 17.0%, branches (`b.w`, `bl`, `blx`, conditional `b.w`) 16.7%, single stores 13.1%, single loads 11.1%,
  `ldrd`/`strd`/exclusive/`tbb` 2.0%, data processing with a shifted register 1.9%, load/store multiple 1.0%,
  everything else (multiplies, divides, register shifts) under 1% each. The interpreter follows this order.
- `movw`/`movt` (ARMv6T2 and later): 40,845 and 34,438. No hardware divide instruction (`sdiv`/`udiv`) was found; the
  kernel library exports `__sce_aeabi_idiv0` and `__sce_aeabi_ldiv0`, the divide-by-zero handlers, so division is in
  software.
- **VFP: 86,164 instructions (8% of the total).** 34,214 loads and stores, 30,578 data-processing and 20,473 register
  transfers, all single precision; double precision is rare (899 in all, 157 of them data-processing, 60 of those on
  registers d16 to d31, which means the 32-register VFP bank is used).
- **NEON: about 1,118 instructions** (0.1%), an approximate count of the Advanced SIMD data-processing and
  structure load/store encodings.
- Barriers and exclusive load/store were searched for with simple patterns and almost nothing was found (4 exclusive
  accesses); this is not a reliable count and the synchronisation primitives probably live in the imported
  libraries, not in the game.
- The architecture revision itself is not stated by the file; the instruction mix is what an ARMv7-A core with VFPv3
  and NEON executes. An earlier pass of this survey undercounted VFP at 34,883 because its pattern missed the
  data-processing encodings; the figures above replace it.

**The five other modules** the game loads (`app0_patched/sce_module/*.suprx.elf`, same method, same caveats):

| Module | Functions | Thumb / ARM | Thumb instructions | movw | VFP single / double | NEON |
|---|---|---|---|---|---|---|
| libc (`SceLibc`) | 1,524 | 1,467 / 57 | 79,556 | 3,401 | 2,673 / 3,912 | 358 |
| libsmart (`SceSmart`) | 1,458 | 1,386 / 72 | 213,580 | 6,459 | 30,012 / 1,518 | 697 |
| libfios2 (`SceLibFios2`) | 587 | 518 / 69 | 40,166 | 3,164 | 3 / 326 | 0 |
| libface (`SceFace`) | 442 | 417 / 25 | 26,557 | 546 | 4,764 / 150 | 445 |
| libult (`SceUlt`) | 177 | 151 / 26 | 21,983 | 2,342 | 0 / 0 | 0 |

Same picture: Thumb-2 with VFP and some NEON, no hardware divide in the Thumb code (the ARM-state routines were not
scanned for it), and an ARM-state minority (the modules' own stubs
and small routines; not examined). Two differences matter: libc uses double precision heavily (3,912 instructions),
and libsmart carries most of the floating point and about 213,000 Thumb instructions, 2.7 times libc's 79,556.

The runtime must therefore handle Thumb-2 with VFP (single and double) and some NEON, and ARM state for the stubs
and the small ARM routines of the modules.

| Option | For | Against |
|---|---|---|
| Interpreter | Simplest, easiest to make correct | Slow; may not hold frame rate |
| Dynamic binary translation (JIT) | Fast enough, no offline step | Large, needs W^X handling on macOS |
| Ahead-of-time translation of the game's code | Fast, can be inspected | Offline step; self-modifying code and indirect jumps need a fallback |

**Exit:** a short decision record (`docs/decisions/0001-cpu-execution.md`) with the chosen option and the measured
reason, and a spike that runs one real function of the game and checks its result against the oracle.

### Phase 3: loader and address space

- Read the game's executable and its modules in our own code (the user supplies a decrypted dump; decryption is out
  of scope).
- Reproduce the 32-bit guest address space layout the game expects, relocations, and the import stubs that trap
  into our system layer.
- What the header shows (measured 2026-12-05): two loadable segments, code at guest address `0x81000000`
  (0x3f19b8 bytes, read and execute) and data at `0x813f2000` (0x389cc bytes in the file, 0x5cc68 in memory, so about
  148 KB of zeroed data), and a third segment of an SCE-specific type (`0x6fffff01`, 0x203d bytes).
- **The five modules do have relocations, and the format is decoded.** libc, libface, libsmart, libult and libfios2 are
  position-independent: two segments of type `0x60000000` hold 12-byte records `[kind << 8 | symbol_segment << 4 |
  target_segment << 16, addend, offset]` (kinds: 2 = 32-bit word, `0x2f` = Thumb-2 `movw`, `0x30` = Thumb-2 `movt`).
  The file is stored as if loaded with segment 0 at `0x81000000` and segment 1 on the next 4 KiB page; a record means
  "write `base[symbol_segment] + addend` at `offset` of `target_segment`". All 9,006 + 4,661 + 950 + 10,993 + 6,021
  records of the five modules (31,631) agree with the value already stored in the file, so the model is confirmed, not
  assumed. The `sce` crate reads them (`Module::relocations`); the `loader` crate applies them (loading a module at the base its file was stored for leaves it byte-identical, which checks the encoder on all 31,631 records). Their imports are
  read as in the executable (for example libsmart imports 30 `SceLibc` functions, 24 `SceLibm`, 10 `SceLibstdcxx` and
  8 `SceLibKernel`; libc imports from `SceFios2` and the kernel libraries).
- **No relocations in the executable.** The ELF has no relocation segment and no section headers, and it is loaded at a fixed address:
  the import entries and 856 words of the data segment are absolute addresses into the two segments, and the running
  game passes shader-program addresses such as `0x81428734` (inside the code segment) to the graphics API unchanged.
  The loader maps the segments where they say and does not patch addresses.
- The third segment is not relocation data either: it is 366 length-prefixed records `<name>:` followed by the same
  four bytes (`02 00 00 81`), the names being stub-library names (`libSceGxm_stub` 69 times, `libSceKernel_stub` 54,
  `libc_stub_01` 38, and so on, 27 distinct names). It looks like linker bookkeeping for the import stubs; the loader
  does not need it *(assumption: nothing in the measured behaviour reads it)*.
- **Entry point.** The export table has one entry with three symbols: one function, the module start routine at
  `0x81212dd1` (an odd address: **the program starts in Thumb state**), and two variables, the module information
  block itself at `0x812dfb60` and one at `0x81424938` that is not identified. The
  module's start field (`+0x44`) holds `0x212dd0`, the same address without the Thumb bit.
- **Function list.** The ARM unwind index (135,080 bytes, 16,885 entries of 8 bytes) is a sorted list of function
  starts, read by the `sce` crate: **16,884 functions and an end marker** (the module information block). 16,592
  functions start in Thumb state (98%) and 292 in ARM state, which is the measured answer to "which instruction set":
  the runtime has to run both, but almost everything is Thumb-2 (the 292 ARM ones are the import stubs, below). 11,651 of the Thumb starts begin with
  `push {.., lr}`; none of the 292 ARM ones begin with `stmdb sp!`. The median function spans 84 bytes and the longest
  97,292 (a span includes any data between functions). The start routine is in the list and is marked as not
  unwindable, which agrees with the export table.
- **Import stubs.** The 295 imported functions each have a 16-byte stub in the code segment, contiguous from
  `0x812de8f0` to `0x812dfb5f` and in ARM state. All 295 hold the same four words: `mvn r0, #0`, `bx lr`, a no-op and a
  zero, so an unlinked import returns -1. The loader replaces each stub with a trap into our system layer. Three
  stubs (all `SceNet`) are not listed in the unwind index.
- Provide the entry point call and the thread-local storage the C runtime expects *(assumption)*.

**Exit:** the executable's two segments are mapped at their fixed addresses, the import stubs are bound to our
system layer, and execution starts at the Thumb entry and stops at the first unimplemented import with that
import's name printed.

### Phase 4: kernel and system layer (without graphics)

Implement the libraries Phase 1 marked as needed to reach the main loop: memory blocks, threads, mutexes,
semaphores, event flags, timing, file access over the user's dump, the display and system parameters, the C
library surface the game links against. Unneeded functions are stubs that log and return a documented value.

**Exit:** the game reaches its main loop and calls `sceGxmInitialize` with no unexplained crash. A log of every
stubbed function and how often it was hit.

**Status (2026-12-06): met for the main loop.** On the decrypted content the game runs its render loop (63 scenes in
6 s of virtual time) with no unhandled import. The per-stub hit-count log is still missing; `MURAMASA_LENIENT=1`
lists unhandled imports, and `MURAMASA_TRACE_IO`/`MURAMASA_TRACE_LIBC` trace file and string calls.

### Phase 5: `sceGxm` over Metal

The 67 functions fall into lifecycle, scenes and surfaces, memory mapping, shaders, draw state and sync
(`docs/game-gxm-imports.md`).

- Pick the API: keep `wgpu` (portable, already used by the bench) or go to Metal directly *(decision, measure the
  cost of `wgpu` for this workload)*.
- Implement the object model first (contexts, render targets, surfaces, sync objects, display queue), then draw
  state, then draws.
- **Shaders.** There are only 64 programs. Two routes: (a) a table keyed by program hash of hand-written shaders
  validated by the bench tests from Phase 0, which needs no instruction decoder; (b) decode the instruction
  encoding and translate generally, which only pays off if a table turns out too brittle. Start with (a) and
  keep (b) as a research item.
- Blending travels inside the fragment programs (the game has no blend setter), so the target's blend must be
  chosen per program variant, as the bench tests already pin for V0, V1, V2 and V5.

**Exit:** the first frame the game presents matches the oracle's frame for that point within the same tolerance the
bench tests use (mean error of a few units of 255 over covered pixels).

### Phase 6: input, audio, saves and the rest

- Controller and touch (the game's menus take touch-cursor input), on macOS game controllers and keyboard.
  Started: `crates/player` opens a window with the software renderer's pictures and the keyboard as the pad
  (`cargo run --release -p player -- game/eboot.bin.elf game/modules`, keys in the file's header); touch, game
  controllers are open. The pad has the buttons and the left analogue stick (keyboard I/J/K/L; the `run` example's
  script takes `stick_up|down|left|right`); the right stick is not wired.
  Speed: the interpreter runs about 96 million instructions a second on this machine (31 million at the start).
  The game does not need the console's 200 million: the scheduler jumps its clock forward whenever every thread
  waits, and 3e9 executed steps were 138.7 s of game time, about 22 million steps per game second. The player holds
  the game's clock to the wall clock, and the software renderer draws in bands on up to eight threads (the credits
  scene went from 161 ms to 36 ms a picture); with a picture of every frame the game keeps 1.0 of real time in the
  credits (4.95 s of game time per 5 s of wall time). Heavier scenes (fights, many large alpha layers) are not
  measured yet; a faster rasteriser inner loop comes before any dynamic recompiler.
  Seen on screen with scripted input (frames outside the repository): the logos and credits, the "Do you wish to
  begin the tutorial?" prompt with its text, Momohime in the forest under the "Muramasa Rebirth Control Tutorial"
  banner with the HUD, the opening illustrations and the "Countless Demon Blades..." prologue. Scripted input by
  virtual time is fragile (a different press changes which screen a later press lands on); a script driven by what is
  on screen would need a hook on the game's state, which does not exist yet.
- Audio: measured in `docs/audio-survey.md`: the game mixes ATRAC9 voices through NGS (CRI Atom middleware) into
  `sceAudioOut`. Done: the output port's blocks are played on the Mac's default device (`crates/player`, cpal) and an
  ATRAC9 decoder (`crates/atrac9`, bit-exact against LibAtrac9). Next: the NGS mixer (voices, racks, patches with a
  volume matrix, master and reverb buses) that feeds the decoder's samples to the port; until then the game is
  silent.
- Save data, system dialogs, trophies and similar: stubs first, real behaviour only where the game depends on it.

**Exit:** a menu can be navigated with a controller and a save written and read back.

### Phase 7: the game, in order

Boot to the title screen, then the Load Game screen, then a new game, then a fight with abilities, then the full
first area. Each step is checked against a reference capture of the same moment and ends with a short report of
what differs.

**Exit:** a play-through of the first area without crashes, with differences from the reference listed and
triaged.

### Phase 8: performance and the player's experience

Frame pacing, resolution scale, shader cache, memory use on the Mac Mini, a launcher, packaging, and a compatibility
note for the next person. Only after Phase 7 works.

## Cross-cutting work

- **Tests.** Keep the bench style: reference observation, model, mutation check. Add an integration harness that runs
  the runtime against captured frames once Phase 5 starts.
- **Docs.** One finding per section, limits stated, sources logged. A phase is not done until its decisions are in
  `docs/SOURCES.md`.
- **CI.** `cargo fmt`, `clippy -D warnings` and the tests that need no GPU or game data. The rest skip.
- **Reviews.** Every change goes through a pull request with CodeRabbit before merging.

## Decisions needed from the maintainer

1. **CPU strategy** (Phase 2). Which of the three options to prototype first.
2. **Scope.** This game only, or a general Vita runtime. A general runtime multiplies Phases 4 to 6.
3. **Graphics API** (Phase 5). `wgpu` or direct Metal.
4. **When to stop Phase 0.** The proposal is one more short round, then stop.

## Risks

- The CPU phase may show the chosen approach cannot hold frame rate on the target machine; the spike is there to
  find that early.
- The 295-function surface may hide behaviours (timing, thread scheduling) that only show up when the game runs.
- Shader fits are tested on captured frames; a program that only appears in a part of the game not yet captured can
  differ. The V3 and V4 variants are the known example.
- Reference captures are heavy (140 to 530 MB each) and the capture process stalls the game; the oracle is
  expensive to use.

## Next three steps

1. Done in a separate PR: the `sce` crate reads the module-information block and the import table with our own code
   (33 libraries, 295 functions, 4 variables, matching the earlier measurement) and, in a second PR, the export
   table (the Thumb entry point) and the unwind index (the function list). The third segment is not relocations (see
   Phase 3) and nothing needs relocating. Next: disassemble a few functions from the list to settle the ARMv7
   revision and the instruction mix, then bind the import stubs.
2. Disassemble enough of the code to settle the instruction-set mix and the architecture revision, then write the
   Phase 2 decision record.
3. Phase 2 spike: choose and run one real game function.
