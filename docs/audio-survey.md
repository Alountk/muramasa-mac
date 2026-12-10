# Audio survey: which interfaces the game calls

Measured with the `run` example over the first 4e9 steps of the decrypted game (about 20 seconds of virtual time, up to
the opening sequence), counting import calls by name. It says what a real audio path has to cover, not how to build it.

## What the game calls

| Interface | Calls seen | Reading |
| --- | --- | --- |
| `sceAudioOutOutput` | about 44 900 | A thread (named "CRI Atom AudioOut" in the thread list) hands a block of samples to the port in a loop, paced by the call itself. |
| `sceAudioOutGetAdopt`, `sceAudioOutSetVolume` | about 44 900 each | Called in the same loop, once per block. |
| `sceNgsSystemUpdate`, `sceNgsVoiceGetStateData` | about 44 900 each | One mixing step per block: the NGS system renders the voices into the buffer that is output. |
| `sceNgsSystemInit` / `Release` | 11 / 10 | Systems are created and torn down during start-up (the middleware probes, then settles). |
| `sceNgsRackInit` | 6 | Racks of voices; the voice definitions asked for are the master and reverb busses, template 1 and the **ATRAC9 voice** (11 requests each). |
| `sceNgsVoicePlay` / `Kill` | 6 / 5 | Voices start and stop; these are the sounds. |
| `sceNgsPatchCreateRouting` / `RemoveRouting`, `sceNgsVoicePatchSetVolumesMatrix` | 387 / 192 / 779 | Routing between voices and busses, with per-patch volume. |
| `sceNgsVoiceLockParams` / `UnlockParams`, `sceNgsVoiceBypassModule`, `sceNgsVoiceGetInfo` | 109 / 109 / 59 / 106 | Parameter updates of the voices (the way a game changes pitch, volume or a module's settings). |

The audio is the CRI Atom middleware on top of NGS. The port output is a plain PCM block per call.

## What a real implementation needs

1. A port: accept the blocks of `sceAudioOutOutput`, pace the call to the block's duration (it is the audio clock the
   middleware runs on) and send the samples to the Mac's audio output. **Done:** the kernel keeps each block, scaled by its port's volume
   (`Kernel::listen_audio`, `take_audio`), and the player converts it to the device's rate and plays it through `cpal`
   (`crates/player/src/audio.rs`). Until the NGS mixer renders voices, what the game outputs is silence.
2. An NGS mixer: voices, racks, patches with a volume matrix, a master bus and a reverb bus.
3. An **ATRAC9 decoder** for the ATRAC9 voice. It is a proprietary codec; any decoder has to be written from public
   documentation or taken from a permissively licensed implementation, with the licence recorded here first.
4. Until then, the import stubs answer without making sound (what the kernel does today), and the audio thread must
   not run faster than real time, or the game's own clock runs away.

## Not measured

- The block size and sample rate (`sceAudioOutOpenPort` arguments were not recorded).
- How many voices play at once in a fight or a cutscene.
- Whether anything besides ATRAC9 (for example plain PCM voices) is used later in the game.
