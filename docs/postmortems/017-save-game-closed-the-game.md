# 017 Saving the game closed the game (this PR)

## Symptom
After a long session the game's "save" ended it: the player exited with `eboot: stopped: Kernel(Unhandled { nid: 1618364346 })`
and nothing was kept.

## Cause
`sceAppUtilSaveDataDataSave` (NID `0x607647BA`) was an import the kernel did not implement, and an import it cannot answer
stops the program. The game's other two save calls were answered as "no save data" (`SlotGetParam`) or not at all
(`DataRemove`), and `savedata0:` was not a device.

## Detection
Replay of the recorded pad script that reaches the save point, with `MURAMASA_TRACE_IO`; the player's last line named the
NID, found in `docs/imports.md`. A later replay, with the call implemented, showed the game's own arguments (one file of
409600 bytes at slot 0) and the layouts of the public header held.

## Fix
`savedata.rs`: a host directory (`MURAMASA_SAVEDATA`, default `~/.muramasa-rust/savedata`) holds `files/` (what the game
reads as `savedata0:`) and `slots/<id>.param`. `DataSave` reads and checks everything before writing anything, `DataRemove`
removes what is named, `SlotGetParam` returns what the last save of that slot stored.

## Test
`crates/kernel/tests/savedata.rs`: slot not found until saved; file, slot parameters and mount point; offsets; directories;
a path that climbs out refuses the whole call with nothing written; no directory means "not mounted"; remove; read back as
`savedata0:`. The check with the real game is the replay above.

## Prevention
An import the game calls at the end of a long session is invisible to short tests: when a feature the game offers (saving)
has never been exercised, run it once with the real game before calling the platform done.
