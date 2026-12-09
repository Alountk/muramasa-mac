# 016 Loading and heavy frames still too long in game time at 450 (this PR)

## Symptom
With the JIT on and the recorded combat session at 1x, 50 to 81 gaps over 50 ms remained, up to 209 ms. About two thirds
were frames where game time equals wall time (the game itself ran 70 to 140 ms of virtual time between two frames:
loading, with `memchr`/`memcmp` loops of libc 19 % of one such window) and the rest start-up. The host was asleep for
45 % of the session, so a faster host would change nothing.

## Cause
The virtual clock charges every instruction the same, so a stretch of loading code takes as long in game time as the
instructions it holds divided by `STEPS_PER_US`. At 450 (one core at 444 MHz, one instruction a cycle) those stretches
are long frames; the console spreads its threads over several cores, which this single clock cannot.

## Detection
Timeline of the session (`MURAMASA_PLAYER_TIMELINE`) classified by game time against wall time and scene preparation,
then `STEPS_PER_US` at 450, 700 and 1000, two runs each: gaps over 50 ms 50 and 81, 37 and 44, 32 and 33; longest gap
209, 133 and 118 ms. Runs of the same setting differ by up to 30 gaps.

## Fix
`STEPS_PER_US = 700`: most of the gain (1000 adds little) with the host still asleep for 45 % of the session.

## Test
`sched::tests::the_virtual_clock_is_the_measured_700_instructions_a_microsecond` pins the value, so a change is a decision.
The check is the timeline above. Pad scripts recorded at 450 no longer play the same fight.

## Prevention
A virtual clock is a claim about the hardware: when a measure says the single shared clock must run ahead of one core,
say so in the constant's documentation.
