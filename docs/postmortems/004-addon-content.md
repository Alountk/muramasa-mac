# 004 Add-on content (PR #88)

## Symptom
After the logos the player went grey, white, then straight to the story; the reference shows the add-on selector
("Play Muramasa Rebirth" / "Genroku Legends") first.

## Cause
The game opens `addcont0:OBOROMURAMASAPK<N>/NinPriPack<N>.cpk` (N = 1 to 4) itself. With the device unmounted the
opens failed (0x80010002) and the game skipped the selector. No `sceAppUtil` call was involved: the first
hypothesis (missing add-on calls) was wrong.

## Detection
`MURAMASA_TRACE_IO=1`, the existing kernel trace now reachable from the player, listed the game's own opens.

## Fix and test
`MURAMASA_ADDCONT` names the decrypted add-on directory, taken as one path (a colon is not a separator) and mounted
as `addcont0`. Trace lines are written with `writeln!` and the error ignored, so a broken stderr never stops the
emulation. There is no unit test for the player's environment handling: the check was a scripted-pad run
(`MURAMASA_PAD`) that reached the selector, the title and "Select Play Style".

## Lesson
Trace the game's own file and device accesses before assuming a missing system call.
