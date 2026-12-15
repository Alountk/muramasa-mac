# 036: the game fell behind real time from the end of the logos, and sound cut

## Symptom

From about 17 seconds in (after the logos) the game ran slow and its sound cut, worse when the menu was driven fast. It
had been fluid in earlier sessions. Every build tried was slow alike, back to the one of 2026-12-11, and so were a
window instead of full screen, another audio device, an idle machine and a restart.

## Cause

Guest code only ran as translated blocks when `MURAMASA_JIT=1` was set, and nothing set it: the switch was off by
default, kept so since it was experimental. Without it the interpreter alone cannot keep up with the game: game time
fell to 0.55 to 0.7 of wall time from second 17 on (`MURAMASA_PLAYER_STATS=1`), with the emulator thread busy in
`cpu::Cpu::execute` for 3606 of 3616 samples and drawing and sound idle. The fluid sessions had run with the variable
set by hand; it is in no file, so a plain launch, an app or a restart lost it.

## How it was found

Not by the usual suspects, each ruled out by measurement: old builds (all slow), window size (the same numbers in a
window and full screen), audio device, disk (1 GB/s), load, thermal state. `MURAMASA_PLAYER_STATS=1` showed game time
against wall time, a `sample` of the process showed where the thread spent it, and the same run with `MURAMASA_JIT=1`
held game time equal to wall time for 35 seconds with the emulator asleep more than half the time.

## Fix

Translated blocks are the default. `MURAMASA_JIT=0` runs the interpreter; the program-counter histogram still does,
and says so only when blocks were asked for. When the system gives no executable memory the player says it runs the
interpreter, slower.

## So that it does not happen again

- The player compares game time with wall time in windows of five seconds, always, not only with `MURAMASA_PLAYER_STATS`. After
  two windows below 0.85 it writes one line to its output (the launcher's `launcher.log` too) saying how fast it runs and
  whether translated blocks or the interpreter alone are running. `Lag` in `main.rs`.
- The launcher starts the player with no arguments and no variables, and a test says so.
- The default is pinned by a test of `jit_choice`.

## Pinned by

`translated_blocks_run_unless_the_interpreter_is_asked_for`,
`the_histogram_needs_the_interpreter_and_says_so_only_when_the_blocks_were_asked_for`, the four `Lag` tests
(`two_windows_behind_in_a_row_are_reported_once_until_it_catches_up` and the others) and
`the_player_is_started_with_the_environment_it_would_have_from_a_terminal`.

## Lesson

A measure beat every guess: the statistics line and one process sample found in minutes what hours of "it feels
slow" comparisons across builds had not. And a switch that a good run depends on must not live only in someone's
command line.
