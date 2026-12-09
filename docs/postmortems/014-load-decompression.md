# 014 The game's loading ran its decompression in the interpreter (this PR)

## Symptom
In play, loading a stretch of the level (the opening act, a new group of enemies) froze the picture for 100 to 900
milliseconds at a time, at game seconds 36, 51-53, 66, 77-80 and 100 of the recorded combat session. The menus ran
well.

## Cause
A program-counter histogram (`MURAMASA_PLAYER_PCHIST=from-to`, game seconds; taken on the revision before this one, with the recorded combat session and these windows: from this revision on, a native run is a single observed step, so the flag no longer samples inside it) over those windows put 60 to 77 % of the
interpreted instructions in one routine, `0x81269bf0`-`0x81269e3f`: the decompression loop that postmortem 013 left
for later. It decodes in place and backwards: a bit stream read from the end of its input, symbols of a flag bit
followed by a byte or by a copy (13-bit distance, a length coded in 2, 3 and 5 bits and then a chain of 8-bit fields),
the output written from its end down to its start.

## Detection
The histogram above; the code read from the user's own executable and disassembled.

## Fix
`kernel::lz` is the routine translated one instruction at a time: registers, memory and the cost charged to the
virtual clock are what the interpreted run gives. It is used only when the routine's 592 bytes hash to the build it
was written from. A call is replaced from its first instruction (the stack frame is built here), runs symbol by
symbol as far as the time slice allows, and leaves the CPU at the second instruction of the decoding loop with the
state in the frame, as the interpreter would be; a symbol that would touch memory that is not mapped, the routine's own
code or its frame is left, undone, to the interpreter; so is a call made while a memory watch is set (it reports each
store), a frame that overlaps the routine, a frame that is not one mapped range, and a symbol whose chain of length
fields costs more than what is left of the slice (it is not scanned to its end). Everything that can fail after the
first byte is written is checked before it. The compressed bytes a symbol reads and the bytes a copy reads from must not
be the live frame either (the native run holds its cursor outside guest memory), and the range checks use full-width
ends so a frame at the top of the address space is still protected.

## Test
`the_replacement_leaves_what_the_interpreted_routine_leaves` runs 1500 random calls (random streams, output apart from
or catching up with the input) on the interpreter and on the replacement and compares the result, the registers the
caller can rely on, the flags, the return, the whole memory area and the instruction count; a second test does the same
with calls longer than a time slice; a third with streams built to use every length code, including chains of all-ones
fields. Changing any one of the translator's constants (a copy's cost, the base of a length code, the chain's step)
fails them. They need the game's executable (`MURAMASA_GAME_ELF=path`), which the repository does not hold: without it
they return at once, so CI does not run them (a path that cannot be read fails them). Two more tests pin that the hooks
run the routine natively (an instruction count above the interpreter-free minimum, and a run cut short that goes on)
and that a watch or an overlapping frame keeps the call interpreted; the chain-length test needs only the table and
runs everywhere.

Result on the recorded combat session (same machine, window at 2x): the game lags the wall clock by 1.4 s at 120 s
instead of 6.3 s, the longest stall after the start drops from 644 to 293 ms and the stalls over 50 ms add up to 4.6 s
instead of 5.6 s. Thirty-two frames of the session, dumped before and after, are identical byte for byte.

## Remaining
The stalls that are left last as long in the game's own time as in wall time: the virtual clock, 200 instructions a
microsecond, charges the loading what a core a third of the console's speed would take. That is the next change.
The decompression still stops at the end of each time slice in the middle of a long copy and hands the rest of the
slice to the interpreter.

## Prevention
Profile the guest before tuning the host. The histogram is a flag of the player now.
