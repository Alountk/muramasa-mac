# 015 The virtual clock ran the game at 44 % of the console's speed (this PR)

## Symptom
After the decompression was made native (014), the game still hitched for 100 to 300 ms when it loaded, and the gap was
the same in the game's own time as in wall time: the stall was in the virtual clock, not in the host.

## Cause
`STEPS_PER_US` was 200, a placeholder from the scheduler's first version. One Cortex-A9 core at 444 MHz retires about
444 instructions a microsecond (450 rounded), and the console runs the game's threads on separate cores. Loading code that takes 20 ms
on the console took 45 ms of game time here (2.25 times as long; 200 / 450 is 44 %).

## Detection
Timeline of the recorded combat session (`MURAMASA_PLAYER_TIMELINE`) at 200, 450 and 900: stalls over 100 ms, 15, 5 and
4; time lost in gaps over 50 ms, 4.6 s, 2.2 s and 2.7 s. 900 gains nothing over 450: there the interpreter's speed
(about 100 million instructions a second) is the limit.

## Fix
`STEPS_PER_US = 450`, with the reasoning in the constant's documentation. It is a floor of what the console does (all of
the game's threads share one clock here).

## Test
The scheduler and kernel suites pass unchanged (nothing asserts the constant's value, only ratios of it). The check is
the timeline above. A pad script recorded under the old clock no longer plays the same fight: combat depends on how many
instructions fit in an instant, so it has to be recorded again.

## Prevention
A virtual clock is a claim about the hardware: state where its number comes from.
