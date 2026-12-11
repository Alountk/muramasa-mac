# How the game drives `sceNgs`

This was measured with the NGS trace (`MURAMASA_TRACE_NGS=1` on the player) over a 92-second session (2026-12-10). The session went through the logos and the title, then loaded save slot 1 with cross every 4 s from 8 s to 32 s. The trace was taken with the null device, which answers every voice as idle. Where the game reacts to that answer, this page says so.

Words are the guest's little-endian 32-bit words in memory order. Field names in quotes are this project's guesses from the values. The vitasdk headers name only the structures listed under Sources.

## The system and its racks

The game initialises and releases the system ten times before it keeps it. Every time it asks for 6 racks, 52 voices, a grain of 256 samples and 48000 Hz (`SceNgsSystemInitParams`). The final set of racks:

| Rack | Voices | Channels | Patches per input | Per output |
|---|---|---|---|---|
| template 1 | 32 | 2 | 0 | 4 |
| ATRAC9 voice | 16 | 2 | 0 | 4 |
| reverb bus | 1 | 2 | 48 | 1 |
| delay bus | 1 | 2 | 48 | 1 |
| distortion bus | 1 | 2 | 48 | 1 |
| master bus | 1 | 2 | 52 | 0 |

Every player voice, of both template 1 and ATRAC9, has four patches from output 0. They go to the master bus, the reverb bus, the delay bus and the distortion bus, each on input 0. The three effect busses each patch to the master bus.

A new patch's matrix is set to identity (`1 0 0 1`) or to zero (`0 0 0 0`), 387 and 384 times. Gains such as 0.31, 0.5, 0.58 and 0.66 on both diagonal entries appear as sounds are given a volume. All four busses are played once each.

## The output

The game takes the mixed sound with `sceNgsVoiceGetStateData(master, module 1, buffer, 0x400)` after each `sceNgsSystemUpdate`. 0x400 bytes is one grain: 256 frames of stereo 16-bit samples. It then outputs the grain to the audio port. The master bus's parameters are never locked.

## Player voices

### ATRAC9 voice, module 0 (interface `0x1015caa`, 0x60 bytes)

This is the ATRAC9 player. A playing voice's block:

```
01015caa 00000060                                   descriptor: id, size
a0c4d570 00000600 00010000 00000100                 buffer 0
a0c4e190 00000600 00000000 00000000                 buffer 1
00000000 00000000 00000000 00000000                 buffer 2
00000000 00000000 00000000 00000000                 buffer 3
473b8000 3f800000                                   48000.0, 1.0
00000000 00000000 00010002 f00f74fe
```

- **Buffers:** four of four words: address, size in bytes, then two words of 16-bit halves. On buffer 0, `00010000` gives 1 in the high half, read as "the next buffer"; buffer 1's zero sends play back to buffer 0. On buffer 0, `00000100` gives 256 in the low half, read as "samples to skip at the start". Both meanings are inferences.
- **After the buffers:** 48000.0 is "playback frequency" and 1.0 is "playback scalar".
- **`00010002`:** read as "channels 2" in the low half; the high half is 1, meaning unknown.
- **The last word:** the ATRAC9 configuration (`fe 74 0f f0` in memory). That is 48 kHz stereo, 128-byte frames, 4 frames to a superframe of 512 bytes. A 0x600-byte buffer holds 3 superframes, 3072 samples (64 ms). The two-buffer ring with a refill is the pattern of a stream.

The game sets a module callback on module 0 (function `0x8123bba7`, data per voice) just before `sceNgsVoicePlay`, and clears it again afterwards.

### Template 1, module 0 (interface `0x1015ce6`, 0x54 bytes)

This is a PCM player. The engine presumably decodes its own formats on the CPU and hands over 16-bit samples. Four buffers of three words each: address, size (0xc00), then `00010000` on buffer 0 and zero on buffer 1, the same ring of two. After the buffers come 48000.0, 1.0, three zero words, `00010002` and a zero word. No template 1 voice was played in this session.

### Module 3 (interface `0x1015cec`, 0x48 bytes), both voices

These are four groups of four words: `0, 24.0, 1.0, 1.5` at rest. Values of 23500.0 and 2400.0 replace the 24.0 when a voice plays. Read as four filter bands (type, frequency, two shape values).

### Module 4 (interface `0x1015ce3`, 0x48 bytes), ATRAC9 voice

This module is bypassed (flag 2) and later unbypassed (flag 0). Its block is mostly 0 and 1.0 values, then `4 3 3` in its last three words. Its meaning is unknown.

## What the null device made the game do

Under the null device, each of the 11 `sceNgsVoicePlay` calls on an ATRAC9 voice was followed at once by `sceNgsVoiceKill`, twice. The voice's buffers were then cleared and set again, and it was played again. The device reported every voice as idle in `sceNgsVoiceGetInfo`.

Since voices report themselves active and play their buffers (2026-12-10), a voice stays playing until the engine stops it. In a 70-second session, four ATRAC9 voices played at once by the title, each with the module 0 callback set. The engine stops and replays them later, and clears the callback first. With no callback delivered, a stream's two buffers were never refilled and played round and round. Callbacks are delivered since T2 (below).

## How the device mixes (2026-12-10)

- **Each `sceNgsSystemUpdate` mixes one grain:** the system's grain (third word of `SceNgsSystemInitParams`) at its rate (fourth word).
- **The players read their buffers:**
  - A played ATRAC9 or template 1 voice reads the buffers that its module 0 block lists, in the layouts above, from buffer 0.
  - A buffer's last word half names the next buffer; a negative or out-of-range index, or a buffer with no address or size, ends the voice.
  - Its loop count replays the buffer that many times.
  - The ATRAC9 player skips the buffer's start skip each time it enters the buffer.
  - It starts each superframe at its boundary.
  - A frame that does not decode ends the voice.
- **Playback at another rate:** the rate is the frequency times the word after it, resampled linearly. The word after it is 1.0 for the music and between about 0.5 and 0.7 for the template 1 sound effects, which are mono HE-VAG ADPCM (`01000001` in place of `00010002`: channels in the low byte, format in the high byte, 1 for HE-VAG). Their buffers hold 16-byte frames: as 16-bit samples, two samples in a row differed by about 13 000 on average, which is noise. Each frame gives 28 samples; its filter index is split across its first two bytes (up to 127), and flag 7 makes it silence. The filters are vgmstream's (ISC).
- **Patches:** each patch adds its source's output, through its gains, to its destination's input. The gains are `matrix[in][out]`: a mono sound effect pans with its first row (`0.269 0.429 0 0`). `ngs.h` names them `matrix[out][in]`, but read that way such a patch sent the whole effect, summed, to the left channel. In a recorded fight the left channel clipped 4789 times and the right none. A patch whose gains were never set carries nothing.
- **The master bus:** its input, clamped to 16 bits, is its module 1 state data.
- **The reverb bus:** while it is played and its module 1 is not bypassed, it gives the reverberation of its input through its own patches, and goes on ringing when nothing feeds it. See below.
- **The delay and distortion busses give nothing.** The game bypasses both when it sets them up and never switches them on (175 s of loading, walking and fighting, 2026-12-11).
- **Module callbacks:**
  - When a player finishes a buffer, the update calls its module 0 callback.
  - The callback runs on the thread inside `sceNgsSystemUpdate`, as `ngs.h` says.
  - It receives a `SceNgsCallbackInfo` on that thread's stack, with reason 1 and the finished buffer's index as the second reason.
  - The game's callback (`0x8123bba7`) treats reason 3 apart, and otherwise refills the stream, passing on the second reason. The values 1 and the index are inferred from that; the header does not give them.
- **`sceNgsVoiceGetInfo`:** a played voice is `ACTIVE`, with `PAUSED` added while paused. Kill and key-off end it at once, since there is no envelope.

## The reverb (2026-12-11)

The game bypasses the reverb's module 1 (`sceNgsVoiceBypassModule(voice, 1, 2)`), writes its parameters and switches it on (flag 0). Effects send to it at about half what they send to the master bus (`0.060 0.043` against `0.120 0.087`).

The block (interface `0x1015ce7`, 0x4c bytes), with the values the game wrote:

| Word | Value | Read as |
|---|---|---|
| 2 | -850.0 | room level, millibels |
| 3 | -3300.0 | room level at high frequencies, millibels |
| 4 | 1.49 | decay time, seconds |
| 5 | 0.54 | decay time at high frequencies, as a ratio |
| 6 | -2560.0 | early reflections, millibels |
| 7 | 0.162 | their delay, seconds |
| 8 | -613.0 | late reverberation, millibels |
| 9 | 0.088 | its delay after the reflections, seconds |
| 10 | 79.0 | diffusion, per cent |
| 11 | 30.0 | density, per cent |
| 12 | 5000.0 | high frequency reference, Hz |
| 13, 14 | 0, 1 | unknown (early reflection patterns?) |
| 15, 16, 17 | 100.0, 80.0, 0.0 | unknown |
| 18 | -10000.0 | dry level, millibels (silent) |

These are the parameters of I3DL2: words 3 to 7 and 9 are those of its published "forest" preset. The names are inferred from that match.

The reverb itself is our own (`crates/kernel/src/ngs_reverb.rs`): six early reflections a side, two all-passes and a network of eight delay lines. It honours the levels, times, ratio, diffusion and reference; not the density or the unknown words. It is not a copy of how the console's reverb sounds.

## Sources

- **Prototypes and named layouts:** vitasdk/vita-headers `include/psp2/ngs.h` (MIT, commit `c00157c`). It gives `SceNgsSystemInitParams`, `SceNgsRackDescription`, `SceNgsPatchSetupInfo`, `SceNgsParamsDescriptor`, `SceNgsVolumeMatrix`, `SceNgsVoiceInfo`, the voice states and the callback information. It also says that the master bus exposes the PCM output, and that module callbacks run on the thread that calls `sceNgsSystemUpdate`.
- **Everything else on this page** was observed in the game's calls by the trace. None of it comes from Vita3K or Project Nativ.

### What the renderer expects of a voice's buffers

A grain is rendered whole, with the frame or two of lookahead its resampling needs, and the callbacks it raised
are called after that. A ring of buffers whose next links send the voice back to a buffer within one grain
therefore plays that buffer again before the game hears that it was finished and refills it. The game's buffers
are each several grains long (see the music streams above), so this does not happen with them. A caller whose
buffers are shorter than a grain gets stale samples, not an error.

### Updates of one system must not overlap

A master bus keeps only its last grain, and `sceNgsVoiceGetStateData` returns that grain, not the one a given
update mixed. An update started while another update of the same system is still calling back (from another
thread, or from inside one of its callbacks) mixes the next grain, and the first update's caller then reads that
next grain. A caller must therefore update a system from one thread, and read its master bus before the next
update. This is a requirement on the caller that nothing enforces.
