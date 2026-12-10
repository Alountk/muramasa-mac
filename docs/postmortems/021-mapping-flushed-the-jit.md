# 021 Every memory allocation threw away all translated code (this PR)

## Symptom
Changing scene stalled the emulator long enough to cut the sound now and then, even after the pacer refilled the
sound queue (postmortem 020).

## Cause
`Memory::map` and `Memory::unmap` asked for a flush of the whole JIT cache, whatever they mapped. The game allocates
and frees data buffers several times a second during play, so the translator kept making the same blocks again: up to
18,000 blocks in a 100 ms window.

## Detection
Temporary counters printed for each 100 ms window in which the game fell behind: blocks compiled and flushes. Then a
count by cause of flush: in 110 s, 484 flushes from mapping changes, none from a full cache until the end, none from
writes to code. Translated code reaches guest memory only through helper calls, so it depends on nothing but the
bytes of the pages it was made from.

## Fix
Mapping and unmapping report only the watched pages inside the range, as writes do. In a scripted 110 s session the
game time lost against the wall clock went from 3.0 s to 0.8 s.

What this did not change: the session still has about as many frames over 50 ms apart, and the same 0.17 s of sound
gaps. A burst of guest work that recurs about every 1.8 s remains, with next to no translation in it.

## Test
`changing_the_mapping_reports_the_watched_pages_it_covers_and_no_others` fails on the old code.

## Lesson
An invalidation should name what changed. "Everything" is correct and can cost more than the work it protects.
