# 0001: How to execute the game's CPU code

Status: **accepted** by the owner on 2026-12-05 (interpreter first; the rest stays a recommendation). Date: 2026-12-05.

## Question

The game's code is 32-bit ARM (Thumb-2 almost everywhere). The target is Apple Silicon (an M2 Pro here), which runs
AArch64. Something has to turn the guest's instructions into host work. Which strategy do we build first?

## What we measured

All from the user's own dump; method and caveats in `ROADMAP.md` Phase 2 and `docs/SOURCES.md`.

| Fact | Value |
|---|---|
| Code to run | the executable plus five modules: 16,884 + 4,188 functions, about 1.41 million Thumb instructions (1,025,181 + 381,842) |
| Instruction set | Thumb-2 (47% of instructions are 32-bit); ARM state only in import stubs and a few small routines |
| Floating point | VFP: 8% of the executable's instructions, mostly single precision; libc uses double precision heavily; libsmart carries most of the rest |
| NEON | rare (about 0.1% in the executable, up to 697 instructions in a module) |
| Divide | no `sdiv`/`udiv` in the Thumb code: division is software |
| Atomics | almost none in the game's own code (4 exclusive accesses); synchronisation lives in the system libraries |
| Addresses | executable fixed at `0x81000000`, no relocations; modules relocatable (record format decoded) |
| System calls | 295 imports, each through a 16-byte stub; the stubs are the natural trap points |
| Function list | the unwind index gives most function starts without a disassembler, but not all: leaf functions need no entry, and three `SceNet` import stubs are absent. Code it omits has to be found by following calls and the import table |

Not measured: how hot the code is. Performance claims below are assumptions until a prototype is timed.

## Options

**A. Interpreter.** Decode and execute one guest instruction at a time in Rust.
- For: smallest, safest, fully testable instruction by instruction; no executable memory; correct first.
- Against: slowest. Whether it is fast enough for 60 frames per second is unknown (the original is a quad-core Cortex-A9 at
  about 444 MHz; this game's rendering is on our GPU path, so the CPU share is what matters).

**B. Dynamic recompilation (JIT).** Translate guest basic blocks to AArch64 at run time and cache them.
- For: the usual route to speed; handles indirect jumps and function pointers because it works from the address actually
  reached; no need to prove the whole program statically.
- Against: macOS needs the JIT entitlement and write/execute toggling for executable memory; a code generator is a large
  amount of work and the hardest part to test; needs the interpreter as an oracle anyway.

**C. Ahead-of-time translation.** Translate every function once, offline, to host code or Rust.
- For: no run-time compiler; the function list is available.
- Against: indirect branches, virtual calls and Thumb/ARM switches make whole-program translation fragile; the five modules
  are relocatable, so their code changes with the load address; any unrecognised instruction stops the build. Large generated output.

## Recommendation

**A first, then B; defer C.**

1. Build the interpreter as the reference implementation, covering Thumb-2, VFP and a little NEON, with the import stubs
   as system-call traps. It is what lets the loader, the system layer and the first frames be tested early, and it becomes
   the oracle that checks any later JIT block by block.
2. Measure with the real game. If a prototype interpreter already holds the frame rate on this machine, B is optional.
3. If it does not, add the JIT behind the same interface, starting with the hottest blocks found by profiling the interpreter.
4. Revisit C only if profiling shows the JIT's compile cost, not execution, is the problem.

Reasons: it is the order in which every later phase gets something runnable; the largest risk (decoding mistakes in about
1.4 million instructions) is cheapest to find in an interpreter; and the choice between B and C needs measurements we do not have.

## Consequences

- A `cpu` crate with a guest-memory abstraction, a Thumb-2/ARM decoder and a VFP/NEON unit, tested against synthetic
  programs and against sequences taken from the real functions.
- The loader (map segments, apply the decoded relocations, patch import stubs into traps) comes before the first real run.
- No decision here constrains the system layer: it sees only "guest called import N with these registers".
- Reversible: the interpreter stays as the oracle whatever is chosen next.

## Open points

- Exact architecture revision (ARMv7-A with VFPv3 and NEON is what the mix suggests; the file does not say).
- Whether Apple Silicon can run 32-bit ARM at all is taken from Apple's documentation (it cannot); this was not tested here.
- Guest threads: the game creates threads (kernel library imports); the CPU core must be usable from several host threads.
