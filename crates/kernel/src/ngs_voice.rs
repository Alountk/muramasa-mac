//! What a playing voice sounds like: the players of the ATRAC9 voice and of template 1, which read the buffers their
//! module 0 parameters list and give stereo frames at the system's rate.
//!
//! The parameter layouts were measured from the game (`docs/ngs.md`). Each buffer is an address, a size in bytes and
//! a word of two 16-bit halves, the loop count then the next buffer to play (-1 for none); the ATRAC9 player adds a
//! word of the samples to skip at the start and at the end. After the buffers come the playback frequency (f32) and
//! a scale of it (f32: 1.0 for the music, about 0.5 to 0.7 for sound effects, which are pitched this way); the
//! ATRAC9 player ends with its configuration word. Template 1's word after the frequency's scale names the channels
//! (low byte) and the format (high byte): 0 for 16-bit samples (`00010002` for the music), 1 for HE-VAG ADPCM
//! (`01000001` for the sound effects; the format byte is an inference from the data those voices play).
use crate::ngs_hevag::{Hevag, FRAME_BYTES, FRAME_SAMPLES};
use loader::Memory;
use std::collections::VecDeque;

/// The fastest a voice plays, as a multiple of the system's rate: far beyond any pitch the game sets (it sets 0.5 to
/// 1), and a bound on the frames one grain decodes.
const MAX_STEP: f64 = 16.0;
/// Reads in a row that may give no frame before a voice that gives nothing is ended: ATRAC9 frames wholly inside the
/// start skip, a skip being at most 65535 samples and the shortest frame 64 samples (65535 / 64 < 1024).
const MAX_IDLE_READS: u32 = 1024;

/// Which player a voice has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Atrac9,
    Pcm,
}

#[derive(Debug, Clone, Copy, Default)]
struct Buffer {
    address: u32,
    size: u32,
    loops: i16,
    next: i16,
    start_skip: u16,
}

/// What a player's parameter block says, read afresh every grain: the game refills and relinks buffers as it plays.
struct Source {
    buffers: [Buffer; 4],
    frequency: f32,
    pitch: f32,
    channels: usize,
    hevag: bool,
    config: u32,
}

impl Source {
    fn read(kind: Kind, memory: &Memory, params: u32) -> Option<Source> {
        let word = |i: u32| memory.read_u32(params + 4 * i).ok();
        let mut buffers = [Buffer::default(); 4];
        let stride = match kind {
            Kind::Atrac9 => 4,
            Kind::Pcm => 3,
        };
        for (i, b) in buffers.iter_mut().enumerate() {
            let at = 2 + stride * i as u32;
            let links = word(at + 2)?;
            *b = Buffer {
                address: word(at)?,
                size: word(at + 1)?,
                loops: links as u16 as i16,
                next: (links >> 16) as u16 as i16,
                start_skip: if kind == Kind::Atrac9 {
                    word(at + 3)? as u16
                } else {
                    0
                },
            };
        }
        let after = 2 + stride * 4;
        let (format, config) = match kind {
            Kind::Atrac9 => (word(22)?, word(23)?),
            Kind::Pcm => (word(19)?, 0),
        };
        Some(Source {
            buffers,
            frequency: f32::from_bits(word(after)?),
            pitch: f32::from_bits(word(after + 1)?),
            channels: usize::from((format as u8).clamp(1, 2)),
            hevag: kind == Kind::Pcm && format >> 24 == 1,
            config,
        })
    }
}

/// A voice's place in its buffers and the frames decoded ahead of the mix.
pub(crate) struct Player {
    kind: Kind,
    buffer: usize,
    /// Bytes of the buffer taken.
    offset: u32,
    /// Whether the buffer's start skip has been set up (it is when the buffer is entered).
    entered: bool,
    loops_done: i16,
    skip: u32,
    /// The ATRAC9 frame within its superframe, and where the superframe starts: a superframe's frames are packed,
    /// and the next superframe starts at its own boundary.
    frame_in_superframe: usize,
    superframe_start: u32,
    decoder: Option<(u32, atrac9::Decoder)>,
    pending: VecDeque<[f32; 2]>,
    /// Where the mix is between the first two pending frames, for playback at another rate.
    position: f64,
    out_of_data: bool,
    /// The HE-VAG decoders, one a channel: their history runs on from one buffer to the next.
    hevag: [Hevag; 2],
    /// The buffers finished since the last look, in order: each is a module callback.
    pub(crate) finished: Vec<u32>,
}

impl Player {
    pub(crate) fn new(kind: Kind) -> Player {
        Player {
            kind,
            buffer: 0,
            offset: 0,
            entered: false,
            loops_done: 0,
            skip: 0,
            frame_in_superframe: 0,
            superframe_start: 0,
            decoder: None,
            pending: VecDeque::new(),
            position: 0.0,
            out_of_data: false,
            hevag: [Hevag::default(); 2],
            finished: Vec::new(),
        }
    }

    /// Whether the voice has played everything its buffers hold.
    pub(crate) fn ended(&self) -> bool {
        self.out_of_data && self.pending.len() as f64 <= self.position
    }

    /// Adds the next `out.len()` frames to `out`, at `rate` frames a second.
    pub(crate) fn render(&mut self, memory: &Memory, params: u32, rate: u32, out: &mut [[f32; 2]]) {
        let Some(source) = Source::read(self.kind, memory, params) else {
            self.out_of_data = true;
            return;
        };
        let positive = |v: f32| v.is_finite() && v > 0.0;
        let frequency = if positive(source.frequency) && rate > 0 {
            f64::from(source.frequency) / f64::from(rate)
        } else {
            1.0
        };
        let step = (frequency
            * if positive(source.pitch) {
                f64::from(source.pitch)
            } else {
                1.0
            })
        .min(MAX_STEP);
        let mut idle = 0;
        for frame in out.iter_mut() {
            let i = self.position.floor() as usize;
            while !self.out_of_data && self.pending.len() < i + 2 {
                let before = self.pending.len();
                if !self.fill(memory, &source) {
                    self.out_of_data = true;
                } else if self.pending.len() == before {
                    idle += 1;
                    if idle > MAX_IDLE_READS {
                        self.out_of_data = true;
                    }
                } else {
                    idle = 0;
                }
            }
            let Some(&a) = self.pending.get(i) else {
                break;
            };
            let b = self.pending.get(i + 1).copied().unwrap_or(a);
            let f = (self.position - i as f64) as f32;
            *frame = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
            self.position += step;
            let done = (self.position.floor() as usize).min(self.pending.len());
            self.pending.drain(..done);
            self.position -= done as f64;
        }
    }

    /// Decodes or reads the next frames of the stream into `pending`; false when the buffers hold no more, or when it
    /// passes from buffer to buffer more often than there are buffers without finding anything to read in them.
    fn fill(&mut self, memory: &Memory, source: &Source) -> bool {
        let mut passed = 0;
        loop {
            let b = source.buffers[self.buffer];
            if b.address == 0 || b.size == 0 {
                return false;
            }
            if !self.entered {
                self.entered = true;
                self.skip = u32::from(b.start_skip);
                self.frame_in_superframe = 0;
            }
            // Less than one frame left is nothing to read.
            let unit = match self.kind {
                Kind::Pcm if source.hevag => (FRAME_BYTES * source.channels) as u32,
                Kind::Pcm => 2 * source.channels as u32,
                Kind::Atrac9 => 1,
            };
            if b.size - self.offset.min(b.size) < unit {
                self.offset = b.size;
            }
            if self.offset >= b.size {
                passed += 1;
                if passed > source.buffers.len() + 1 {
                    return false;
                }
                self.offset = 0;
                self.entered = false;
                // A loop replays the buffer: the game hears of a buffer when the voice leaves it.
                if b.loops < 0 {
                    continue;
                }
                if self.loops_done < b.loops {
                    self.loops_done += 1;
                    continue;
                }
                self.finished.push(self.buffer as u32);
                self.loops_done = 0;
                match usize::try_from(b.next) {
                    Ok(next) if next < source.buffers.len() => self.buffer = next,
                    _ => return false,
                }
                continue;
            }
            return match self.kind {
                Kind::Atrac9 => self.decode(memory, source, b),
                Kind::Pcm if source.hevag => self.decode_hevag(memory, source, b),
                Kind::Pcm => self.read_pcm(memory, source, b),
            };
        }
    }

    fn decode(&mut self, memory: &Memory, source: &Source, b: Buffer) -> bool {
        if self.decoder.as_ref().map(|d| d.0) != Some(source.config) {
            match atrac9::Decoder::new(source.config.to_le_bytes()) {
                // A new config starts a new superframe where the stream stands.
                Ok(d) => {
                    self.decoder = Some((source.config, d));
                    self.frame_in_superframe = 0;
                }
                Err(_) => return false,
            }
        }
        let Some((_, decoder)) = self.decoder.as_mut() else {
            return false;
        };
        let info = decoder.info();
        if self.frame_in_superframe == 0 {
            self.superframe_start = self.offset;
        }
        let Some(superframe_end) = self
            .superframe_start
            .checked_add(info.superframe_bytes as u32)
        else {
            return false;
        };
        let superframe_end = superframe_end.min(b.size);
        let Some(address) = span(b, self.offset, superframe_end.saturating_sub(self.offset)) else {
            return false;
        };
        let Ok(data) = memory.read(
            address,
            (superframe_end.saturating_sub(self.offset)) as usize,
        ) else {
            return false;
        };
        let mut samples = vec![0i16; info.frame_samples * info.channels];
        let Ok(taken) = decoder.decode_frame(data, &mut samples) else {
            return false;
        };
        self.offset += taken as u32;
        self.frame_in_superframe += 1;
        if self.frame_in_superframe == info.frames_per_superframe {
            self.frame_in_superframe = 0;
            self.offset = self.superframe_start + info.superframe_bytes as u32;
        }
        self.push(&samples, info.channels);
        true
    }

    fn read_pcm(&mut self, memory: &Memory, source: &Source, b: Buffer) -> bool {
        let frame_bytes = 2 * source.channels as u32;
        let frames = ((b.size - self.offset) / frame_bytes).min(256);
        if frames == 0 {
            self.offset = b.size;
            return true;
        }
        let Some(address) = span(b, self.offset, frames * frame_bytes) else {
            return false;
        };
        let Ok(bytes) = memory.read(address, (frames * frame_bytes) as usize) else {
            return false;
        };
        let samples: Vec<i16> = bytes
            .chunks_exact(2)
            .map(|s| i16::from_le_bytes([s[0], s[1]]))
            .collect();
        self.offset += frames * frame_bytes;
        self.push(&samples, source.channels);
        true
    }

    /// One HE-VAG frame of each channel (a stereo voice's frames taking turns, by inference).
    fn decode_hevag(&mut self, memory: &Memory, source: &Source, b: Buffer) -> bool {
        let bytes = (FRAME_BYTES * source.channels) as u32;
        if b.size - self.offset < bytes {
            self.offset = b.size;
            return true;
        }
        let Some(address) = span(b, self.offset, bytes) else {
            return false;
        };
        let Ok(data) = memory.read(address, bytes as usize) else {
            return false;
        };
        let mut samples = vec![0i16; FRAME_SAMPLES * source.channels];
        for (channel, frame) in data.chunks_exact(FRAME_BYTES).enumerate() {
            let mut decoded = [0i16; FRAME_SAMPLES];
            self.hevag[channel].decode(frame, &mut decoded);
            for (i, s) in decoded.iter().enumerate() {
                samples[i * source.channels + channel] = *s;
            }
        }
        self.offset += bytes;
        self.push(&samples, source.channels);
        true
    }

    /// Queues interleaved samples as stereo frames, after the skip still owed.
    fn push(&mut self, samples: &[i16], channels: usize) {
        for frame in samples.chunks_exact(channels) {
            if self.skip > 0 {
                self.skip -= 1;
                continue;
            }
            let l = f32::from(frame[0]) / 32768.0;
            let r = frame.get(1).map_or(l, |&s| f32::from(s) / 32768.0);
            self.pending.push_back([l, r]);
        }
    }
}

/// The guest address of `len` bytes at `offset` into buffer `b`, if that span does not run past the top of the
/// address space (a buffer the guest placed there ends its voice, rather than wrapping round to another address). A
/// span may end exactly at the top: its exclusive end needs 33 bits.
fn span(b: Buffer, offset: u32, len: u32) -> Option<u32> {
    let address = b.address.checked_add(offset)?;
    (u64::from(address) + u64::from(len) <= 1 << 32).then_some(address)
}
