# 018 The game ran at half speed: every pad read waited for another vertical blank (this PR)

## Symptom
In play, after loading a save and in combat, everything moved in slow motion, about half speed. Frame pacing looked
healthy: 30 presented frames a second, game time equal to wall time, no new gaps over 50 ms, the host asleep 85 % of the
time. The reference runtime's overlay shows 60 FPS at 1.00x for the same game.

## Cause
`sceCtrlReadBufferPositive` waited for the next vertical blank on every call. The game's main loop waits for a blank
(`sceDisplayWaitVblankStartCB`) and then reads the pad, so each step of the loop cost two blanks: 30 steps a second
instead of 60. The game advances its world once per step, hence half speed. On the console the controller is sampled
at every blank and a read only waits when the latest sample was already read, so a read right after a blank answers at
once.

## Detection
A per-call trace (thread, call, return address, virtual time) of two frames showed the logic thread's pattern: wait
for a blank, read the pad, and the read blocking 16.7 ms more before the frame's work. Earlier hypotheses were ruled
out by measurement first: a faster virtual clock (`STEPS_PER_US` 1400) left 30 frames a second unchanged, and running
the game's display-queue callback filled its timestamp ring but changed neither rate.

## Fix
The kernel remembers, for each thread, the blank whose sample its last read took; a read waits for the next blank only
when the thread took that sample already. Readers do not take samples from each other: with one shared record, two
readers waiting for the same blank both answered with it, and with a record that only the first taker gets, a reader at
every blank starved the others (both found in review). The game now presents 60 frames a second at 1x, with the same
gaps as before.

## Test
`ctrl::a_game_that_waits_for_a_blank_and_then_reads_the_pad_steps_once_per_blank` runs the game's loop pattern for ten
steps and requires each to end one blank after the previous; it fails on the old code. The read test now pins both
cases: a new sample answers at once, a taken one waits for the next blank; and
`ctrl::every_reading_thread_takes_each_blanks_sample_once` runs three readers side by side. Pad scripts recorded before this change no
longer play the same session (the game's steps happen twice as often).

## Prevention
This defect came back as "slowness" several times (postmortems 016 and the experiments around it) because every check
measured throughput (frames handed over, gaps, game time against wall time), and those were all healthy: the game was
slow by its own rules, not because the host was late. Two rules follow:
- Compare the presented frame rate with the reference runtime's (60) before tuning the clock or the pacing; a rate
  that does not move when the clock doubles points at a blocking call, not at speed.
- A blocking call blocks on a condition, not for a fixed time: write down the condition (here, "no sample newer than
  the last one read") and pin it with a test of the caller's pattern, not of the call alone.
