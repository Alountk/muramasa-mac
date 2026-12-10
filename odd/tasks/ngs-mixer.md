# ngs-mixer: mix the game's voices so that it makes sound

Objective: replace the null `sceNgs` device with a mixer that decodes the ATRAC9 voices (`crates/atrac9`) and hands the master bus's PCM to the game, which outputs it through `sceAudioOut` (played on the Mac since #123).
Branch: one PR per task, stacked to main. Delivery: stacked-to-main, one PR at a time (the user's standing workflow). Test runner: `cargo test --workspace`.

## Specs
- S1 (user, 2026-12-10, verbatim): "dale, sigue con el mezclador NGS"
- S2 (plan the user approved with "dale", 2026-12-10): "3. Mezclador NGS (voces, racks, patches con matriz de volumen, buses master y reverb, la voz ATRAC9)", the third of three PRs after the Mac output (#123) and the ATRAC9 decoder (#124).
- S3 (measured, `docs/audio-survey.md`): the game is CRI Atom over NGS. It asks for the master and reverb busses, template 1 and the ATRAC9 voice. One thread ("CRI Atom AudioOut") calls `sceNgsSystemUpdate` and `sceNgsVoiceGetStateData` about 44 900 times each in 20 s, then outputs one block to port 0 (48 kHz, stereo, 256 frames). Today every block is silence (peak 0, measured 2026-12-10).
- S4 (allowed sources, `CLEANROOM.md`): vitasdk/vita-headers `include/psp2/ngs.h` (MIT, commit `c00157c`) gives the prototypes, `SceNgsParamsDescriptor`, `SceNgsVolumeMatrix`, `SceNgsVoiceInfo`, the voice states and the error codes. It says the master bus "exposes PCM output to the caller", that module callbacks run on the thread calling `sceNgsSystemUpdate`, and that `sceNgsVoiceGetStateData` needs the exact state size. It does not give the module parameter layouts (ATRAC9 player, master bus, reverb). Those must be measured from what the game writes. Vita3K and Project Nativ source stay forbidden.

## Tasks
- T1 (S3, S4): an NGS trace (`MURAMASA_TRACE_NGS`) that records what the game asks of NGS: rack descriptions, each locked module's parameters as unlocked, patches and their volume matrices, state reads (module and size), module callbacks, play, key-off and kill. Run the game through the logos, the title and the first scene, and write down what it uses in `docs/ngs.md`. Route: inline. Status: done, branch feat/ngs-trace. Tests: `the_trace_names_a_rack_by_its_definition_and_records_parameters_as_they_change`, `a_state_read_is_traced_once_for_each_voice_module_and_size`, `a_refused_rack_is_traced_with_its_error` and `without_the_trace_nothing_is_recorded`.
- T2 (S4, T1): guest callbacks from a kernel call, if T1 shows that the game sets module callbacks and relies on them. Route: inline. Status: pending.
- T3 (S2, T1): voices that play. ATRAC9 player voices decode their buffers with `crates/atrac9`. Patches carry them through their volume matrices to the master bus. The master bus's PCM reaches the game the way T1 shows. Route: inline. Status: done, branch feat/ngs-voices. Tests: the ten voice tests in `crates/kernel/tests/ngs.rs` (`a_played_voice_is_active_until_it_is_killed` to `an_atrac9_voice_plays_its_stream_after_the_start_skip`, the last against the reference files under `MURAMASA_AT9_DIR`). Seven were RED first; the other two pinned behaviour the null device already had.
- T4 (S2, T1): the remaining busses the game routes through (reverb, template 1), at least as pass-through. Route: inline. Status: pending.
- T5 (S1): the game is heard. Check it in the player, and against the reference where a capture of its sound is available. Route: inline. Status: pending.

## Log
- L1 2026-12-10 (user): "dale, sigue con el mezclador NGS"
- L2 2026-12-10: the kernel has no way for a kernel call to run guest code (`Res` has return, block and exit only), so callbacks are a task of their own (T2).
- L3 2026-12-10: 92-second trace (logos, title, save loaded). Output: the game reads the master bus's module 1 state, 0x400 bytes (one grain of 256 stereo s16 frames). Players: the ATRAC9 voice's module 0 is a 4-buffer list plus the ATRAC9 config word, and template 1's module 0 is a 4-buffer PCM list. Each voice has 4 patches (master, reverb, delay, distortion) with identity or zero matrices. Each play is followed at once by kill, likely because the null voice reports itself idle. A module 0 callback (`0x8123bba7`) is set around play. Details are in `docs/ngs.md`.
- L4 2026-12-10: the next step is T3 before T2. A voice that reports itself active and plays its buffers should show whether the engine waits for the callback (stream refill) or polls.
- L5 2026-12-10: T3 in the game (70 s, save loaded). The loudest sample went from 0 to 9415 at 10 s and to 32768 from 30 s. The play-then-kill loop is gone: four ATRAC9 voices play at once, each with its module 0 callback set. Without callbacks the stream buffers are never refilled and play round and round, so T2 is next.

