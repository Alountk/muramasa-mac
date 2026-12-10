# jit-vfp: translate the VFP instructions natively (JIT stage 3)

Objective: scenes where the emulator cannot keep up (game time below wall time, emulator never asleep) run at 1x; the VFP instructions are the largest share of what the JIT still interprets. Branch: feat/jit-vfp. Delivery: ask-on-risk, one PR per task. Test runner: `cargo test --workspace` (the JIT's random-program oracle against the interpreter is the main check).

## Specs
- S1 (user, 2026-12-10, verbatim): "entonces no es mejor que miremos primero el push/pop, it, ldm/stm y coma flotante?" — answered with the measured order, accepted with "dale".
- S2 (measured, loaded save played by script, `MURAMASA_JIT_STATS`): 20 % of instructions interpreted; of those, VFP loads/stores (`vldr`/`vstr` 0xed80/0xedc0 classes, `vldm`/`vstm` 0xec80) ~34 %, VFP data processing (0xee00/0xee40/0xee80/0xeec0) ~25 %, NEON ~12 %, push/pop/ldm/stm ~8 %, shifted 32-bit data processing and multiplies ~7 %. Blocks average 5.3 instructions; the block dispatch loop is 19 % of the emulator thread.
- S3 (measured, user's slow scene): game time 3.6 s per 5 s wall, emulator asleep 0.3 s of 5; profile: interpreter ~40 %, dispatch 19 %, translated code 12 %.
- S4: every native form gives exactly what the interpreter gives (registers, flags, FPSCR, memory, error and its pc and address), proven by the random-program oracle extended with the new forms, and mutation checks.
- Order (accepted): 1) VFP loads/stores, 2) VFP data processing, 3) push/pop/ldm/stm, 4) block chaining, 5) NEON.

## Tasks
- T1 (S2, S4): `vldr`/`vstr`/`vldm`/`vstm` (including `vpush`/`vpop`) through word-block helpers. Route: inline. Done, commit c90a2ff; oracle + 4 mutations killed.
- T2 (S2, S4): VFP data processing (`vadd`, `vsub`, `vmul`, `vnmul`, `vmla`, `vmls`, `vnmla`, `vnmls`, `vdiv`, `vmov`, `vabs`, `vneg`, `vsqrt`, `vcmp`, `vcvt`), `vmov` core/VFP, `vmrs`. Route: inline. Done, commit ac2cb65; 120k oracle rounds over 3 seeds; mutations killed except the always-slow-path one (equivalent by design); interpreter NaN choice fixed (FPProcessNaNs) with a pinning test.
- T3 (S2): push/pop, ldm/stm. Route: inline.
- T4 (S2): block chaining. Route: inline.
- T5 (S2): NEON. Route: inline.

## Log
- L1 2026-12-10 (user): "dale" (to: "¿Empiezo con la coma flotante VFP en ese orden?").
- L2 2026-12-10: T1+T2 measured at 1x on the scripted loaded save: interpreted 22 % -> 10 %, user CPU 33.9 -> 31.3 s per 70 s. PR pending.
