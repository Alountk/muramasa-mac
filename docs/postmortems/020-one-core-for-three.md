# 020 The picture froze while the game decompressed (this PR)

## Symptom
The opening presentation, and loading in general, froze the picture for 60 to 135 ms at a time: 10 to 13 gaps over
50 ms in the scripted save session, longest 137 ms. Reported by the user during the presentation.

## Cause
Every guest thread shared one emulated core. While the game's decompression thread (`CRI FS Data Decompression 0`) had
work, it held that core for 50 to 100 ms of game time; the main thread, which builds each frame, was ready all that
while but ran only when the starvation rule gave it a slice (about 4 % of the time). On the console the game's threads
are spread over three cores, so the main thread goes on drawing while decompression runs.

## Detection
A temporary per-frame report (instructions each thread ran between two frames, and how many of them while another
thread was ready) over the gaps of `MURAMASA_PLAYER_TIMELINE`: in every loading gap the decompression thread ran 45 to
105 ms with the main thread ready the whole time.

## Fix
The scheduler models the console's three cores (`sched::CORES`): the runnable threads of the best three priorities (and
any tied with the third) take turns a slice at a time, the one that waited longest first, then the better priority.
While `k` of them share the cores, an instruction counts `1/k` of an instruction's time (`clock` in sixths, `share`), so
three threads running for a slice each take the time of one slice, as they would side by side. One thread alone counts
as before; equal priorities rotate as before.

## Test
`sched::tests::the_best_three_priorities_share_the_cores_and_a_fourth_waits` and
`with_fewer_threads_than_cores_a_low_priority_one_runs_too` pin the turns and the clock share; the old test that a
lower-priority thread never runs while main does (`the_highest_priority_thread_runs_first`) described one core and now
states only that a thread outranking the running one runs at once. The check in the game: gaps over 50 ms 13 and 10 →
2 and 2, longest 137 ms → 57 ms; user CPU 27.1 s → 26.7 s; the same files opened in the same order.

## Prevention
A scheduling rule is a claim about the console: when one thread starves another in a measure, ask what the console's
cores would do before tuning the clock.
