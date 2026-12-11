# 030: the game stopped the first time it unlocked a trophy

## Symptom

Playing on, the game ended with `eboot: stopped: Kernel(Unhandled { nid: 3013061156 })`.

## Cause

`0xB397AA24` is `sceNpTrophyUnlockTrophy`. The kernel layer answered the other trophy calls (context, handle, unlock
state) with a trophy set that could never change, and the unlock call itself was left out because nothing in the
first minutes of play reaches it. A call the kernel does not know stops the game by design.

## How it was found

The user reached the first trophy. The nid was looked up in `docs/imports.md`; a run of `main` with a fresh save did not
stop within 40 s, so it needed progress in the game, not the logo change being tested.

## Fix

The call is accepted and the trophy is recorded; `sceNpTrophyGetTrophyUnlockState` shows what was unlocked, and
`trophies.bin` in the save folder keeps the set between runs. Tests in `crates/kernel/tests/savedata.rs`.

## Lesson

Every import the game can reach needs an answer; the ones only reached by playing are found by playing. The trophy
set is not shown to the user yet (no notification), which is left for later.
