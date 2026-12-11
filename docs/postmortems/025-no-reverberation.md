# 025: sound effects had no reverberation

## Symptom

Sounds were dry. Nobody had reported it; it was a known gap of the first mixer.

## Cause

Every voice of the game sends its sound to the master bus and to three effect busses. The mixer only mixed the
master bus.

## How it was found

The NGS trace over a session with fighting: the game bypasses the delay and distortion busses and never switches
them on, but switches the reverb on, with parameters, and sends it the sound effects.

## Fix

The reverb bus is a reverb (`crates/kernel/src/ngs_reverb.rs`), driven by the game's parameters and bypass. In the
game it returns about a quarter of the level it is sent, as those parameters ask: it is meant to be subtle.

## Pinned by

The `reverb` tests in `crates/kernel/tests/ngs.rs`.
