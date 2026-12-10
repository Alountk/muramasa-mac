//! The game's sound on the host: the buffers the game outputs (`kernel::AudioBlock`) are converted to the host
//! device's rate as interleaved stereo floats and queued for the device's callback.
//!
//! The emulator runs on the game's virtual clock, held to the wall clock, so the queue stays short. When it does
//! not (the game stalls, or runs unpaced), the queue is held between two bounds: past `MAX_QUEUED` the oldest
//! frames are dropped, and an empty queue plays silence.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use kernel::AudioBlock;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The most audio the queue holds before it drops the oldest, in seconds: what the sound may lag the picture.
const MAX_QUEUED: f32 = 0.2;

/// Converts the game's blocks to stereo floats at one rate, by linear interpolation. Its position between two input
/// frames carries over from one block to the next, so consecutive blocks join without a click.
#[derive(Debug)]
pub struct Converter {
    rate: u32,
    /// The last input frame of the previous block, and where the next output frame falls after it (in input frames;
    /// below 1 it lies between that frame and the first of the next block).
    last: [f32; 2],
    phase: f64,
    started: bool,
}

impl Converter {
    pub fn new(rate: u32) -> Converter {
        Converter {
            rate,
            last: [0.0; 2],
            phase: 0.0,
            started: false,
        }
    }

    /// Appends `block` to `out` as interleaved left/right frames at the converter's rate.
    pub fn convert(&mut self, block: &AudioBlock, out: &mut Vec<f32>) {
        let channels = usize::from(block.channels.max(1));
        let frames: Vec<[f32; 2]> = block
            .samples
            .chunks_exact(channels)
            .map(|f| {
                let left = f32::from(f[0]) / 32768.0;
                let right = f32::from(f[channels - 1]) / 32768.0;
                [left, right]
            })
            .collect();
        if frames.is_empty() {
            return;
        }
        if !self.started {
            // The first frame is played as it is, not faded in from silence.
            self.last = frames[0];
            self.phase = 1.0;
            self.started = true;
        }
        let step = f64::from(block.freq) / f64::from(self.rate);
        // Input frame `k` of the block is at position `k + 1` after `last`, which is position 0.
        let at = |k: usize| if k == 0 { self.last } else { frames[k - 1] };
        while self.phase <= frames.len() as f64 {
            let k = self.phase.floor() as usize;
            let t = (self.phase - k as f64) as f32;
            let a = at(k);
            let b = if k < frames.len() { frames[k] } else { a };
            out.push(a[0] + (b[0] - a[0]) * t);
            out.push(a[1] + (b[1] - a[1]) * t);
            self.phase += step;
        }
        self.phase -= frames.len() as f64;
        self.last = frames[frames.len() - 1];
    }
}

/// Interleaved stereo frames waiting for the device, at most `limit` samples of them.
#[derive(Debug)]
pub struct Queue {
    samples: VecDeque<f32>,
    limit: usize,
}

impl Queue {
    pub fn new(limit: usize) -> Queue {
        Queue {
            samples: VecDeque::new(),
            limit: limit & !1,
        }
    }

    /// Adds `samples`, dropping the oldest frames past the limit. The limit bounds what was queued before: a batch
    /// longer than the limit is kept whole.
    pub fn push(&mut self, samples: &[f32]) {
        self.samples.extend(samples);
        let limit = self.limit.max(samples.len());
        // Whole frames only, so left and right keep their places.
        let excess = (self.samples.len().saturating_sub(limit) + 1) & !1;
        self.samples.drain(..excess.min(self.samples.len()));
    }

    /// Fills `out` from the front of the queue, and with silence once it runs out.
    pub fn fill(&mut self, out: &mut [f32]) {
        for o in out {
            *o = self.samples.pop_front().unwrap_or(0.0);
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.samples.len()
    }
}

/// The host's output device, playing what [`Speaker::play`] is given.
pub struct Speaker {
    converter: Converter,
    queue: Arc<Mutex<Queue>>,
    scratch: Vec<f32>,
    // Kept alive: dropping it stops the sound.
    _stream: cpal::Stream,
}

impl Speaker {
    /// Opens the default output device, or says why it could not.
    pub fn open() -> Result<Speaker, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("no output device")?;
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!(
                "the device takes {:?} samples, not 32-bit floats",
                supported.sample_format()
            ));
        }
        let config: cpal::StreamConfig = supported.config();
        let rate = config.sample_rate;
        let channels = usize::from(config.channels);
        if channels == 0 {
            return Err("the device has no channels".into());
        }
        let queue = Arc::new(Mutex::new(Queue::new(
            (MAX_QUEUED * rate as f32) as usize * 2,
        )));
        let from = queue.clone();
        let mut stereo = Vec::new();
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |out: &mut [f32], _| {
                    let frames = out.len() / channels;
                    stereo.resize(frames * 2, 0.0);
                    match from.lock() {
                        Ok(mut q) => q.fill(&mut stereo),
                        Err(_) => stereo.fill(0.0),
                    }
                    // Left and right to the first two channels; a mono device gets their mean, others silence.
                    for (o, s) in out.chunks_exact_mut(channels).zip(stereo.chunks_exact(2)) {
                        match o.len() {
                            1 => o[0] = (s[0] + s[1]) / 2.0,
                            _ => {
                                o.fill(0.0);
                                o[0] = s[0];
                                o[1] = s[1];
                            }
                        }
                    }
                },
                |e| eprintln!("-- audio: {e}"),
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Speaker {
            converter: Converter::new(rate),
            queue,
            scratch: Vec::new(),
            _stream: stream,
        })
    }

    /// Queues the game's blocks for the device.
    pub fn play(&mut self, blocks: &[AudioBlock]) {
        self.scratch.clear();
        for b in blocks {
            self.converter.convert(b, &mut self.scratch);
        }
        if let Ok(mut q) = self.queue.lock() {
            q.push(&self.scratch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(freq: u32, channels: u16, samples: &[i16]) -> AudioBlock {
        AudioBlock {
            freq,
            channels,
            samples: samples.to_vec(),
        }
    }

    #[test]
    fn a_block_at_the_device_rate_is_played_as_it_is() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        c.convert(&block(48000, 2, &[16384, -16384, 0, 32767]), &mut out);
        assert_eq!(out, vec![0.5, -0.5, 0.0, 32767.0 / 32768.0]);
    }

    #[test]
    fn a_mono_block_plays_on_both_sides() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        c.convert(&block(48000, 1, &[8192, -8192]), &mut out);
        assert_eq!(out, vec![0.25, 0.25, -0.25, -0.25]);
    }

    #[test]
    fn a_lower_rate_is_interpolated_and_blocks_join_smoothly() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        c.convert(&block(24000, 1, &[0, 16384]), &mut out);
        c.convert(&block(24000, 1, &[0]), &mut out);
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        // Every input frame, with the midpoint between each two, across the join of the blocks.
        assert_eq!(left, vec![0.0, 0.25, 0.5, 0.25, 0.0]);
    }

    #[test]
    fn many_blocks_keep_the_rate_ratio() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        for _ in 0..100 {
            c.convert(&block(44100, 2, &[0; 2 * 441]), &mut out);
        }
        // 1 s of 44.1 kHz is 48 000 frames, give or take the one in flight.
        assert!(
            (47_999..=48_001).contains(&(out.len() / 2)),
            "{}",
            out.len()
        );
    }

    #[test]
    fn a_fresh_batch_longer_than_the_limit_is_kept_whole() {
        // A guest buffer may be longer than the queue's bound (16 384 frames at 48 kHz is 0.34 s): what bounds the
        // queue is the backlog before it, not the batch itself.
        let mut q = Queue::new(4);
        q.push(&[1.0, 2.0]);
        q.push(&[3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
        assert_eq!(q.len(), 6);
        let mut out = [0.0; 6];
        q.fill(&mut out);
        assert_eq!(out, [3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    }

    #[test]
    fn the_queue_drops_the_oldest_frames_and_plays_silence_once_empty() {
        let mut q = Queue::new(4);
        q.push(&[1.0, 2.0, 3.0, 4.0]);
        q.push(&[5.0, 6.0]);
        assert_eq!(q.len(), 4);
        let mut out = [9.0; 6];
        q.fill(&mut out);
        assert_eq!(out, [3.0, 4.0, 5.0, 6.0, 0.0, 0.0]);
    }
}
