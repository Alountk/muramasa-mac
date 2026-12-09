# 013 The start-up spent two fifths of its time in the game's copy loops (this PR)

## Symptom
The first seconds (logos, loading) ran at about half the game's own speed: 2.3 s of wall time before the first picture
and 8.6 s until the 30th, with pictures a tenth of a second to a second apart.

## Cause
The interpreter is the bottleneck of the start-up (about 100 million instructions a second against the 200 million
the virtual clock assumes). A sample of the program counter every 211 instructions put 39 % of the first twelve seconds
in six halfwords at `0x8124a038`-`0x8124a04e`: the game's own byte copy and word fill loops, which the interpreter ran
one element at a time.

## Detection
Profile of the emulator thread (`sample`), then a histogram of the program counter over the first twelve seconds; the
hot code was read from the user's own executable.

## Fix
`kernel::accel` replaces the five small routines at `0x8124a028`, `0x8124a036`, `0x8124a046`, `0x8124a052` and
`0x8124a060` (zero bytes, copy bytes, fill words, zero words, copy words) by native ones. A routine is replaced only
when its code in memory is, halfword for halfword, the code the replacement was written from; the replacement leaves
registers, flags and memory as the loop does and charges the virtual clock the instructions the loop would have taken.
A loop never runs past what is left of the thread's time slice: it stops inside the loop, where the interpreter would be, and goes on from there at the next slice, so thread switches come where they did. Overlapping copies, stores into the routine itself, an IT block, ARM state, an unmapped range or an ARM-state return stay interpreted; the code is checked again on every call. Pinned by tests that run
each routine hooked and unhooked over several sizes and compare registers, flags, pc and memory.

Result on the start-up (unpaced, same machine): first picture 2.3 s -> 0.5 s, 30th picture 8.6 s -> 5.9 s (3.8 s before the time-slice rule, which review showed was needed to keep thread switches where they were).

## Remaining
About three quarters of the interpreted time after this is one function near `0x81269c10` (a decompression loop);
replacing it needs its format understood and is not done here (done in 014).

## Prevention
Profile before optimising the interpreter itself: the time was in a handful of loops, not spread over the instruction set.
